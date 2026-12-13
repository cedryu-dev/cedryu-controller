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
use serde::{Deserialize, Serialize};

/// Canonical face, shoulder, system, and D-pad buttons independent of controller brand.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u32)]
pub enum Button {
    South = 1 << 0,
    East = 1 << 1,
    West = 1 << 2,
    North = 1 << 3,
    L1 = 1 << 4,
    R1 = 1 << 5,
    L2 = 1 << 6,
    R2 = 1 << 7,
    L3 = 1 << 8,
    R3 = 1 << 9,
    Select = 1 << 10,
    Start = 1 << 11,
    Home = 1 << 12,
    Share = 1 << 13,
    DpadUp = 1 << 14,
    DpadDown = 1 << 15,
    DpadLeft = 1 << 16,
    DpadRight = 1 << 17,
}

/// Compact bitmask representing currently pressed canonical buttons.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ButtonSet(pub u32);

impl ButtonSet {
    pub const EMPTY: Self = Self(0);

    #[inline]
    pub const fn contains(self, button: Button) -> bool {
        (self.0 & (button as u32)) != 0
    }

    #[inline]
    pub fn set(&mut self, button: Button, pressed: bool) {
        if pressed {
            self.0 |= button as u32;
        } else {
            self.0 &= !(button as u32);
        }
    }

    #[inline]
    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// Hardcoded non-overridable Panic Combo: L1 + R1 + Select + Start.
    #[inline]
    pub const fn is_panic_combo_held(self) -> bool {
        self.contains(Button::L1)
            && self.contains(Button::R1)
            && self.contains(Button::Select)
            && self.contains(Button::Start)
    }
}

/// Normalized stick coordinates in [-1.0, 1.0].
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct StickPair {
    pub x: f32,
    pub y: f32,
}

/// 3-axis gyroscope sample in degrees/sec (canonical right-handed frame).
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct GyroSample {
    pub pitch_dps: f32,
    pub yaw_dps: f32,
    pub roll_dps: f32,
}

/// Single touchpad contact point normalized in [0.0, 1.0].
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct TouchPoint {
    pub active: bool,
    pub tracking_id: u16,
    pub x: f32,
    pub y: f32,
}

/// Touchpad state supporting up to 2 simultaneous contact points plus click.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct TouchpadState {
    pub clicked: bool,
    pub touches: [TouchPoint; 2],
}

/// Hardware capabilities exposed by an input device.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Capabilities {
    pub has_left_stick: bool,
    pub has_right_stick: bool,
    pub has_analog_triggers: bool,
    pub has_gyro: bool,
    pub has_touchpad: bool,
    pub has_rumble: bool,
}

/// Unified canonical snapshot produced by an input reader for one polling frame.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct CanonicalInputState {
    pub buttons: ButtonSet,
    pub left_stick: StickPair,
    pub right_stick: StickPair,
    pub left_trigger: f32,
    pub right_trigger: f32,
    pub gyro: Option<GyroSample>,
    pub touchpad: Option<TouchpadState>,
    pub sequence: u64,
}
