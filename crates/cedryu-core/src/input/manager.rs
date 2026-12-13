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
use super::driver::{select_driver, InputDriver};
use super::{InputError, InputEvent};
use cedryu_common::SlotStatus;
use std::collections::HashSet;
use std::time::{Duration, Instant};

pub const MAX_PLAYER_SLOTS: usize = 4;

pub(crate) trait RawHidTransport: Send {
    fn unique_id(&self) -> &str;
    fn vid_pid(&self) -> (u16, u16);
    fn product_name(&self) -> &str;
    fn read_nonblocking(&mut self, buf: &mut [u8]) -> Result<Option<usize>, InputError>;
}

pub(crate) struct DiscoveredDevice {
    pub transport: Box<dyn RawHidTransport>,
}

pub struct PlayerSlot {
    pub slot_index: u8,
    pub device_id: String,
    pub name: String,
    pub driver: Box<dyn InputDriver>,
    pub transport: Box<dyn RawHidTransport>,
    pub sequence: u64,
}

#[derive(Debug, Clone)]
pub enum SlotEvent {
    Connected { slot: u8, name: String },
    Report { slot: u8, event: InputEvent },
    Disconnected { slot: u8 },
}

/// Manages hotplug discovery, self-loop filtering, and up to 4 multi-player controller slots.
/// Slot 0 (Player 1) drives the desktop mouse and rescue layer.
pub struct DeviceManager {
    slots: [Option<PlayerSlot>; MAX_PLAYER_SLOTS],
    last_scan: Instant,
}

impl DeviceManager {
    pub fn new() -> Self {
        Self {
            slots: Default::default(),
            last_scan: Instant::now() - Duration::from_secs(5),
        }
    }

    pub fn slot_statuses(&self) -> Vec<SlotStatus> {
        self.slots
            .iter()
            .enumerate()
            .map(|(idx, slot)| match slot {
                Some(s) => SlotStatus {
                    slot: idx as u8,
                    connected: true,
                    device_name: Some(s.name.clone()),
                    driver: Some(s.driver.driver_kind().to_string()),
                },
                None => SlotStatus {
                    slot: idx as u8,
                    connected: false,
                    device_name: None,
                    driver: None,
                },
            })
            .collect()
    }

    pub fn poll_all(&mut self) -> Vec<SlotEvent> {
        let mut events = Vec::new();

        if self.last_scan.elapsed() >= Duration::from_millis(750) {
            self.last_scan = Instant::now();
            self.scan_hotplug(&mut events);
        }

        let mut buf = [0u8; 64];
        for idx in 0..MAX_PLAYER_SLOTS {
            let mut disconnected = false;
            if let Some(slot) = self.slots[idx].as_mut() {
                loop {
                    match slot.transport.read_nonblocking(&mut buf) {
                        Ok(Some(n)) if n > 0 => {
                            slot.sequence = slot.sequence.wrapping_add(1);
                            if let Some(canonical) = slot.driver.parse_report(&buf[..n], slot.sequence)
                            {
                                events.push(SlotEvent::Report {
                                    slot: idx as u8,
                                    event: InputEvent::Report(canonical),
                                });
                            }
                        }
                        Ok(_) => break,
                        Err(InputError::Disconnected) | Err(InputError::Io(_)) => {
                            disconnected = true;
                            break;
                        }
                    }
                }
            }
            if disconnected {
                self.slots[idx] = None;
                events.push(SlotEvent::Disconnected { slot: idx as u8 });
            }
        }

        events
    }

    fn scan_hotplug(&mut self, events: &mut Vec<SlotEvent>) {
        let active_ids: HashSet<String> = self
            .slots
            .iter()
            .flatten()
            .map(|s| s.device_id.clone())
            .collect();

        let discovered = discover_devices(&active_ids);
        for dev in discovered {
            let Some(free_idx) = self.slots.iter().position(|s| s.is_none()) else {
                break;
            };
            let (vid, pid) = dev.transport.vid_pid();
            let driver = select_driver(vid, pid);
            let name = dev.transport.product_name().to_string();
            let device_id = dev.transport.unique_id().to_string();

            self.slots[free_idx] = Some(PlayerSlot {
                slot_index: free_idx as u8,
                device_id,
                name: name.clone(),
                driver,
                transport: dev.transport,
                sequence: 0,
            });
            events.push(SlotEvent::Connected {
                slot: free_idx as u8,
                name,
            });
        }
    }
}

fn discover_devices(active_ids: &HashSet<String>) -> Vec<DiscoveredDevice> {
    #[cfg(windows)]
    {
        super::windows_hid::discover_new_devices(active_ids)
    }
    #[cfg(target_os = "linux")]
    {
        super::linux_hidraw::discover_new_devices(active_ids)
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        let _ = active_ids;
        Vec::new()
    }
}
