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
use crate::output::keyboard::{KeyboardOutput, RescueKeyChord};
use cedryu_common::{Button, ButtonSet};

/// Hardcoded non-overridable Home Rescue Layer for mouse-less boot/desktop recovery and OSK.
#[derive(Default)]
pub struct HomeRescueLayer {
    prev_buttons: ButtonSet,
    active: bool,
}

impl HomeRescueLayer {
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Processes Slot 1 input. Returns `true` when Rescue Layer consumed input this frame.
    pub fn process(
        &mut self,
        buttons: ButtonSet,
        lock_safe_mode: bool,
        kbd: &mut dyn KeyboardOutput,
    ) -> bool {
        let home_held = buttons.contains(Button::Home);
        self.active = home_held;

        if !home_held {
            self.prev_buttons = buttons;
            return false;
        }

        let rising = |btn: Button| -> bool {
            buttons.contains(btn) && !self.prev_buttons.contains(btn)
        };

        // Always allow OSK trigger (even on Lock Screen / UAC Safe Mode).
        if rising(Button::South) {
            let _ = kbd.send_rescue_chord(RescueKeyChord::OskTrigger);
        }

        if !lock_safe_mode {
            if rising(Button::DpadRight) {
                let _ = kbd.send_rescue_chord(RescueKeyChord::AltTab);
            }
            if rising(Button::DpadLeft) {
                let _ = kbd.send_rescue_chord(RescueKeyChord::AltShiftTab);
            }
            if rising(Button::Start) {
                let _ = kbd.send_rescue_chord(RescueKeyChord::TaskManager);
            }
            if rising(Button::DpadUp) {
                let _ = kbd.send_rescue_chord(RescueKeyChord::VolumeUp);
            }
            if rising(Button::DpadDown) {
                let _ = kbd.send_rescue_chord(RescueKeyChord::VolumeDown);
            }
            if rising(Button::Share) {
                let _ = kbd.send_rescue_chord(RescueKeyChord::VolumeMute);
            }
            if rising(Button::Select) {
                let _ = kbd.send_rescue_chord(RescueKeyChord::PowerMenu);
            }
        }

        self.prev_buttons = buttons;
        true
    }
}
