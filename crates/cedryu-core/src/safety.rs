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
use cedryu_common::ButtonSet;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WatchdogEvent {
    None,
    Tripped(&'static str),
    Recovered,
}

/// Releases all virtual outputs if controller disconnects/stalls or cedryu-agent drops >200ms.
pub struct Watchdog {
    timeout: Duration,
    last_controller_seen: Option<Instant>,
    last_agent_heartbeat: Option<Instant>,
    controller_connected: bool,
    tripped: bool,
}

impl Watchdog {
    pub fn new(timeout_ms: u64) -> Self {
        Self {
            timeout: Duration::from_millis(timeout_ms),
            last_controller_seen: None,
            last_agent_heartbeat: None,
            controller_connected: false,
            tripped: false,
        }
    }

    pub fn is_tripped(&self) -> bool {
        self.tripped
    }

    pub fn on_controller_connected(&mut self, now: Instant) {
        self.controller_connected = true;
        self.last_controller_seen = Some(now);
    }

    pub fn on_controller_report(&mut self, now: Instant) {
        self.controller_connected = true;
        self.last_controller_seen = Some(now);
    }

    pub fn on_controller_disconnected(&mut self) -> WatchdogEvent {
        self.controller_connected = false;
        self.last_controller_seen = None;
        if !self.tripped {
            self.tripped = true;
            return WatchdogEvent::Tripped("controller disconnected");
        }
        WatchdogEvent::None
    }

    pub fn on_agent_heartbeat(&mut self, now: Instant) {
        self.last_agent_heartbeat = Some(now);
    }

    pub fn evaluate(&mut self, now: Instant) -> WatchdogEvent {
        let controller_timed_out = self.controller_connected
            && self
                .last_controller_seen
                .is_some_and(|t| now.saturating_duration_since(t) > self.timeout);

        let agent_timed_out = self
            .last_agent_heartbeat
            .is_some_and(|t| now.saturating_duration_since(t) > self.timeout);

        if controller_timed_out || agent_timed_out {
            if !self.tripped {
                self.tripped = true;
                let reason = if controller_timed_out {
                    "controller input timeout"
                } else {
                    "cedryu-agent heartbeat timeout"
                };
                return WatchdogEvent::Tripped(reason);
            }
            return WatchdogEvent::None;
        }

        if self.tripped && self.controller_connected && self.last_controller_seen.is_some() {
            self.tripped = false;
            return WatchdogEvent::Recovered;
        }

        WatchdogEvent::None
    }
}

/// Hardcoded non-overridable Panic Combo (`L1 + R1 + Select + Start` held for 3s).
pub struct PanicComboDetector {
    hold_duration: Duration,
    hold_started: Option<Instant>,
    fired_for_current_hold: bool,
}

impl PanicComboDetector {
    pub fn new(hold_ms: u64) -> Self {
        Self {
            hold_duration: Duration::from_millis(hold_ms),
            hold_started: None,
            fired_for_current_hold: false,
        }
    }

    /// Returns `true` once when the combo has been held continuously for `hold_duration`.
    pub fn update(&mut self, buttons: ButtonSet, now: Instant) -> bool {
        if !buttons.is_panic_combo_held() {
            self.hold_started = None;
            self.fired_for_current_hold = false;
            return false;
        }

        let start = *self.hold_started.get_or_insert(now);
        if !self.fired_for_current_hold && now.saturating_duration_since(start) >= self.hold_duration
        {
            self.fired_for_current_hold = true;
            return true;
        }

        false
    }
}
