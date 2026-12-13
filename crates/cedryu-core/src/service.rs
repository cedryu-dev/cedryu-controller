// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 Cedryu Contributors
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the
// GNU General Public License for more details.
use crate::input::manager::{DeviceManager, SlotEvent, MAX_PLAYER_SLOTS};
use crate::input::InputEvent;
use crate::ipc::{spawn_ipc_server, IpcHandler, IpcServerHandle};
use crate::lock_mode::LockModeMonitor;
use crate::output::keyboard::{create_keyboard_output, KeyboardOutput};
use crate::output::mouse::{create_mouse_output, MouseButtons, MouseOutput};
use crate::output::xbox::{create_virtual_xbox_output, VirtualXboxOutput};
use crate::rescue::HomeRescueLayer;
use crate::safety::{PanicComboDetector, Watchdog, WatchdogEvent};
use cedryu_common::config::CedryuConfig;
use cedryu_common::ipc::{default_ipc_endpoint, DaemonStatus, SlotStatus, VirtualOutputStatus};
use cedryu_common::{Button, CanonicalInputState, APP_VERSION};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const POLL_INTERVAL: Duration = Duration::from_millis(8);

struct SharedRuntime {
    mouse_enabled: bool,
    pending_mode_release: bool,
    slots: Vec<SlotStatus>,
    latest_inputs: [Option<CanonicalInputState>; MAX_PLAYER_SLOTS],
    watchdog_tripped: bool,
    panic_triggered_count: u64,
    safe_mode: bool,
    lock_safe_mode: bool,
    rescue_layer_active: bool,
    virtual_xbox_status: VirtualOutputStatus,
    agent_heartbeat_at: Option<Instant>,
}

pub struct CoreState {
    runtime: Mutex<SharedRuntime>,
}

impl CoreState {
    fn new(config: &CedryuConfig, virtual_xbox_status: VirtualOutputStatus) -> Self {
        Self {
            runtime: Mutex::new(SharedRuntime {
                mouse_enabled: config.mouse_enabled,
                pending_mode_release: false,
                slots: Vec::new(),
                latest_inputs: [None; MAX_PLAYER_SLOTS],
                watchdog_tripped: false,
                panic_triggered_count: 0,
                safe_mode: false,
                lock_safe_mode: false,
                rescue_layer_active: false,
                virtual_xbox_status,
                agent_heartbeat_at: None,
            }),
        }
    }
}

impl IpcHandler for CoreState {
    fn get_status(&self) -> DaemonStatus {
        let rt = self.runtime.lock().expect("runtime mutex");
        let slot0 = rt.slots.first();
        DaemonStatus {
            version: APP_VERSION.to_string(),
            mouse_enabled: rt.mouse_enabled,
            virtual_xbox_status: rt.virtual_xbox_status.clone(),
            controller_connected: rt.slots.iter().any(|s| s.connected),
            controller_name: slot0.and_then(|s| s.device_name.clone()),
            slots: rt.slots.clone(),
            watchdog_tripped: rt.watchdog_tripped,
            panic_triggered_count: rt.panic_triggered_count,
            safe_mode: rt.safe_mode,
            lock_safe_mode: rt.lock_safe_mode,
            rescue_layer_active: rt.rescue_layer_active,
        }
    }

    fn get_input_snapshot(&self, slot: u8) -> Option<CanonicalInputState> {
        let rt = self.runtime.lock().expect("runtime mutex");
        rt.latest_inputs.get(slot as usize).copied().flatten()
    }

    fn toggle_mouse(&self, enabled: Option<bool>) -> bool {
        let mut rt = self.runtime.lock().expect("runtime mutex");
        let next = enabled.unwrap_or(!rt.mouse_enabled);
        if next != rt.mouse_enabled {
            rt.mouse_enabled = next;
            rt.pending_mode_release = true;
            if next {
                rt.safe_mode = false;
            }
            tracing::info!(mouse_enabled = next, "mouse mode changed via IPC");
        }
        rt.mouse_enabled
    }

    fn heartbeat(&self) {
        let mut rt = self.runtime.lock().expect("runtime mutex");
        rt.agent_heartbeat_at = Some(Instant::now());
    }
}

pub struct CoreService {
    config: CedryuConfig,
    state: Arc<CoreState>,
    device_manager: DeviceManager,
    mouse: Box<dyn MouseOutput>,
    keyboard: Box<dyn KeyboardOutput>,
    xbox_slots: [Option<Box<dyn VirtualXboxOutput>>; MAX_PLAYER_SLOTS],
    watchdog: Watchdog,
    panic_detector: PanicComboDetector,
    lock_monitor: LockModeMonitor,
    rescue_layer: HomeRescueLayer,
    _ipc_server: IpcServerHandle,
    last_agent_heartbeat_seen: Option<Instant>,
    slot_inputs: [Option<CanonicalInputState>; MAX_PLAYER_SLOTS],
}

impl CoreService {
    pub fn start(config: CedryuConfig) -> std::io::Result<Self> {
        let mouse = create_mouse_output();
        let keyboard = create_keyboard_output();
        let xbox0 = create_virtual_xbox_output(config.virtual_xbox_enabled);
        let xbox_status = xbox0.status();
        let xbox_slots: [Option<Box<dyn VirtualXboxOutput>>; MAX_PLAYER_SLOTS] =
            [Some(xbox0), None, None, None];

        let state = Arc::new(CoreState::new(&config, xbox_status));
        let endpoint = config
            .ipc_endpoint
            .clone()
            .unwrap_or_else(default_ipc_endpoint);
        let ipc_server = spawn_ipc_server(endpoint, Arc::clone(&state))?;

        Ok(Self {
            watchdog: Watchdog::new(config.watchdog_timeout_ms),
            panic_detector: PanicComboDetector::new(config.panic_combo_hold_ms),
            lock_monitor: LockModeMonitor::new(),
            rescue_layer: HomeRescueLayer::default(),
            config,
            state,
            device_manager: DeviceManager::new(),
            mouse,
            keyboard,
            xbox_slots,
            _ipc_server: ipc_server,
            last_agent_heartbeat_seen: None,
            slot_inputs: [None; MAX_PLAYER_SLOTS],
        })
    }

    pub fn run(&mut self, shutdown: &AtomicBool) {
        tracing::info!(version = APP_VERSION, "cedryu-core service loop started");

        while !shutdown.load(Ordering::Acquire) {
            self.step(Instant::now());
            std::thread::sleep(POLL_INTERVAL);
        }

        self.release_all_outputs();
        tracing::info!("cedryu-core service loop stopped cleanly");
    }

    fn step(&mut self, now: Instant) {
        let (lock_safe_mode, lock_changed) = self.lock_monitor.poll(now);
        if lock_changed {
            tracing::warn!(lock_safe_mode, "OS Lock/UAC Safe Mode state changed");
            self.release_all_outputs();
        }

        let (mouse_enabled, mode_release, heartbeat) = {
            let mut rt = self.state.runtime.lock().expect("runtime mutex");
            let release = rt.pending_mode_release;
            rt.pending_mode_release = false;
            rt.lock_safe_mode = lock_safe_mode;
            (rt.mouse_enabled, release, rt.agent_heartbeat_at)
        };

        if mode_release {
            self.release_all_outputs();
        }

        if let Some(hb) = heartbeat {
            if self.last_agent_heartbeat_seen != Some(hb) {
                self.last_agent_heartbeat_seen = Some(hb);
                self.watchdog.on_agent_heartbeat(hb);
            }
        }

        let events = self.device_manager.poll_all();
        for ev in events {
            match ev {
                SlotEvent::Connected { slot, name } => {
                    tracing::info!(slot = slot + 1, controller = %name, "controller connected");
                    if slot == 0 {
                        self.watchdog.on_controller_connected(now);
                    } else if self.xbox_slots[slot as usize].is_none() {
                        self.xbox_slots[slot as usize] =
                            Some(create_virtual_xbox_output(self.config.virtual_xbox_enabled));
                    }
                }
                SlotEvent::Report {
                    slot,
                    event: InputEvent::Report(input),
                } => {
                    let idx = slot as usize;
                    if idx < MAX_PLAYER_SLOTS {
                        self.slot_inputs[idx] = Some(input);
                    }
                    if slot == 0 {
                        self.watchdog.on_controller_report(now);
                        if self.panic_detector.update(input.buttons, now) {
                            tracing::warn!(
                                "Panic Combo (L1+R1+Select+Start 3s) triggered: resetting to safe mouse mode"
                            );
                            self.release_all_outputs();
                            let mut rt = self.state.runtime.lock().expect("runtime mutex");
                            rt.mouse_enabled = true;
                            rt.safe_mode = true;
                            rt.panic_triggered_count = rt.panic_triggered_count.saturating_add(1);
                        }
                    }
                }
                SlotEvent::Disconnected { slot } => {
                    tracing::warn!(slot = slot + 1, "controller disconnected");
                    let idx = slot as usize;
                    if idx < MAX_PLAYER_SLOTS {
                        self.slot_inputs[idx] = None;
                        if let Some(xbox) = self.xbox_slots[idx].as_mut() {
                            xbox.release_all();
                        }
                    }
                    if slot == 0 {
                        if let WatchdogEvent::Tripped(reason) =
                            self.watchdog.on_controller_disconnected()
                        {
                            tracing::warn!(reason, "watchdog tripped; releasing all virtual outputs");
                            self.release_all_outputs();
                        }
                    }
                }
                SlotEvent::Report { .. } => {}
            }
        }

        match self.watchdog.evaluate(now) {
            WatchdogEvent::Tripped(reason) => {
                tracing::warn!(reason, "watchdog tripped; releasing all virtual outputs");
                self.release_all_outputs();
            }
            WatchdogEvent::Recovered => {
                tracing::info!("watchdog recovered");
            }
            WatchdogEvent::None => {}
        }

        let slot_statuses = self.device_manager.slot_statuses();
        {
            let mut rt = self.state.runtime.lock().expect("runtime mutex");
            rt.slots = slot_statuses;
            rt.latest_inputs = self.slot_inputs;
            rt.watchdog_tripped = self.watchdog.is_tripped();
            rt.rescue_layer_active = self.rescue_layer.is_active();
        }

        if self.watchdog.is_tripped() {
            return;
        }

        // Slot 0 (Player 1) controls desktop mouse & hardcoded Home Rescue Layer.
        if let Some(input0) = self.slot_inputs[0] {
            let rescue_consumed =
                self.rescue_layer
                    .process(input0.buttons, lock_safe_mode, self.keyboard.as_mut());

            if !rescue_consumed {
                if lock_safe_mode || mouse_enabled {
                    self.apply_mouse_mapping(&input0);
                } else if let Some(xbox) = self.xbox_slots[0].as_mut() {
                    let _ = xbox.submit(&input0);
                }
            }
        }

        // Slots 1..3 forward directly to their respective virtual Xbox targets when not locked.
        if !lock_safe_mode {
            for idx in 1..MAX_PLAYER_SLOTS {
                if let (Some(input), Some(xbox)) =
                    (self.slot_inputs[idx], self.xbox_slots[idx].as_mut())
                {
                    let _ = xbox.submit(&input);
                }
            }
        }
    }

    fn apply_mouse_mapping(&mut self, input: &CanonicalInputState) {
        let dz = self.config.stick_deadzone;
        let sens = self.config.mouse_sensitivity;
        let apply_dz = |v: f32| -> f32 {
            let mag = v.abs();
            if mag <= dz {
                0.0
            } else {
                ((mag - dz) / (1.0 - dz)).copysign(v)
            }
        };

        let dx = (apply_dz(input.left_stick.x) * sens).round() as i32;
        let dy = (-apply_dz(input.left_stick.y) * sens).round() as i32;
        let rs_wheel = (apply_dz(input.right_stick.y) * 30.0).round() as i32;
        let wheel = if rs_wheel != 0 {
            rs_wheel
        } else if input.buttons.contains(Button::DpadUp) {
            30
        } else if input.buttons.contains(Button::DpadDown) {
            -30
        } else {
            0
        };

        let buttons = MouseButtons {
            left: input.buttons.contains(Button::South) || input.buttons.contains(Button::R2),
            right: input.buttons.contains(Button::East) || input.buttons.contains(Button::L2),
            middle: input.buttons.contains(Button::R3),
        };

        if let Err(err) = self.mouse.apply(dx, dy, buttons, wheel) {
            tracing::debug!(%err, "mouse output failed");
        }
    }

    fn release_all_outputs(&mut self) {
        self.mouse.release_all();
        self.keyboard.release_all();
        for xbox in self.xbox_slots.iter_mut().flatten() {
            xbox.release_all();
        }
    }
}
