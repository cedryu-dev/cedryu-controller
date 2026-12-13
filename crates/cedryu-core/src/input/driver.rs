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
use cedryu_common::{
    Button, ButtonSet, CanonicalInputState, Capabilities, GyroSample, StickPair, TouchPoint,
    TouchpadState,
};

pub const NINTENDO_VID: u16 = 0x057E;
pub const SWITCH_PRO_PID: u16 = 0x2009;
pub const SONY_VID: u16 = 0x054C;
pub const DS4_V1_PID: u16 = 0x05C4;
pub const DS4_V2_PID: u16 = 0x09CC;
pub const DUALSENSE_PID: u16 = 0x0CE6;
pub const DUALSENSE_EDGE_PID: u16 = 0x0DF2;
pub const MICROSOFT_VID: u16 = 0x045E;

/// Abstraction implemented by each hardware-specific gamepad protocol decoder.
pub trait InputDriver: Send {
    fn driver_kind(&self) -> &'static str;
    fn capabilities(&self) -> Capabilities;
    fn parse_report(&mut self, report: &[u8], sequence: u64) -> Option<CanonicalInputState>;
}

pub fn select_driver(vid: u16, pid: u16) -> Box<dyn InputDriver> {
    if vid == NINTENDO_VID && pid == SWITCH_PRO_PID {
        Box::new(SwitchProDriver)
    } else if vid == SONY_VID && (pid == DUALSENSE_PID || pid == DUALSENSE_EDGE_PID) {
        Box::new(DualSenseDriver)
    } else if vid == SONY_VID && (pid == DS4_V1_PID || pid == DS4_V2_PID) {
        Box::new(Ds4Driver)
    } else if vid == MICROSOFT_VID {
        Box::new(XboxDriver)
    } else {
        Box::new(GenericHidDriver)
    }
}

pub struct SwitchProDriver;

impl InputDriver for SwitchProDriver {
    fn driver_kind(&self) -> &'static str {
        "switch-pro"
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            has_left_stick: true,
            has_right_stick: true,
            has_analog_triggers: false,
            has_gyro: true,
            has_touchpad: false,
            has_rumble: true,
        }
    }

    fn parse_report(&mut self, report: &[u8], sequence: u64) -> Option<CanonicalInputState> {
        if report.is_empty() {
            return None;
        }
        match report[0] {
            0x30 if report.len() >= 12 => {
                let mut buttons = ButtonSet::EMPTY;
                let b_right = report[3];
                let b_shared = report[4];
                let b_left = report[5];

                buttons.set(Button::North, (b_right & 0x02) != 0);
                buttons.set(Button::West, (b_right & 0x01) != 0);
                buttons.set(Button::South, (b_right & 0x04) != 0);
                buttons.set(Button::East, (b_right & 0x08) != 0);
                buttons.set(Button::R1, (b_right & 0x40) != 0);
                buttons.set(Button::R2, (b_right & 0x80) != 0);

                buttons.set(Button::Select, (b_shared & 0x01) != 0);
                buttons.set(Button::Start, (b_shared & 0x02) != 0);
                buttons.set(Button::R3, (b_shared & 0x04) != 0);
                buttons.set(Button::L3, (b_shared & 0x08) != 0);
                buttons.set(Button::Home, (b_shared & 0x10) != 0);
                buttons.set(Button::Share, (b_shared & 0x20) != 0);

                buttons.set(Button::DpadDown, (b_left & 0x01) != 0);
                buttons.set(Button::DpadUp, (b_left & 0x02) != 0);
                buttons.set(Button::DpadRight, (b_left & 0x04) != 0);
                buttons.set(Button::DpadLeft, (b_left & 0x08) != 0);
                buttons.set(Button::L1, (b_left & 0x40) != 0);
                buttons.set(Button::L2, (b_left & 0x80) != 0);

                let (lx, ly) = decode_switch_12bit_stick(&report[6..9]);
                let (rx, ry) = decode_switch_12bit_stick(&report[9..12]);

                let gyro = if report.len() >= 25 {
                    let gx = i16::from_le_bytes([report[19], report[20]]) as f32 * 0.061;
                    let gy = i16::from_le_bytes([report[21], report[22]]) as f32 * 0.061;
                    let gz = i16::from_le_bytes([report[23], report[24]]) as f32 * 0.061;
                    Some(GyroSample {
                        pitch_dps: gx,
                        yaw_dps: gz,
                        roll_dps: gy,
                    })
                } else {
                    None
                };

                Some(CanonicalInputState {
                    buttons,
                    left_stick: StickPair { x: lx, y: ly },
                    right_stick: StickPair { x: rx, y: ry },
                    left_trigger: if buttons.contains(Button::L2) { 1.0 } else { 0.0 },
                    right_trigger: if buttons.contains(Button::R2) { 1.0 } else { 0.0 },
                    gyro,
                    touchpad: None,
                    sequence,
                })
            }
            0x3F if report.len() >= 12 => parse_simple_16bit_sticks(report, sequence),
            _ => GenericHidDriver.parse_report(report, sequence),
        }
    }
}

pub struct DualSenseDriver;

impl InputDriver for DualSenseDriver {
    fn driver_kind(&self) -> &'static str {
        "dualsense"
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            has_left_stick: true,
            has_right_stick: true,
            has_analog_triggers: true,
            has_gyro: true,
            has_touchpad: true,
            has_rumble: true,
        }
    }

    fn parse_report(&mut self, report: &[u8], sequence: u64) -> Option<CanonicalInputState> {
        // USB report ID 0x01 (64 bytes), BT report ID 0x31 (offset +1)
        let off = match report.first().copied() {
            Some(0x01) if report.len() >= 42 => 0usize,
            Some(0x31) if report.len() >= 43 => 1usize,
            _ => return GenericHidDriver.parse_report(report, sequence),
        };

        let norm_u8 = |v: u8| ((v as f32 - 128.0) / 127.0).clamp(-1.0, 1.0);
        let lx = norm_u8(report[off + 1]);
        let ly = -norm_u8(report[off + 2]);
        let rx = norm_u8(report[off + 3]);
        let ry = -norm_u8(report[off + 4]);
        let lt = report[off + 5] as f32 / 255.0;
        let rt = report[off + 6] as f32 / 255.0;

        let mut buttons = ButtonSet::EMPTY;
        let b1 = report[off + 8];
        let b2 = report[off + 9];
        let b3 = report[off + 10];
        apply_hat_dpad(&mut buttons, b1 & 0x0F);

        buttons.set(Button::West, (b1 & 0x10) != 0); // Square
        buttons.set(Button::South, (b1 & 0x20) != 0); // Cross
        buttons.set(Button::East, (b1 & 0x40) != 0); // Circle
        buttons.set(Button::North, (b1 & 0x80) != 0); // Triangle

        buttons.set(Button::L1, (b2 & 0x01) != 0);
        buttons.set(Button::R1, (b2 & 0x02) != 0);
        buttons.set(Button::L2, (b2 & 0x04) != 0 || lt > 0.25);
        buttons.set(Button::R2, (b2 & 0x08) != 0 || rt > 0.25);
        buttons.set(Button::Select, (b2 & 0x10) != 0); // Create
        buttons.set(Button::Start, (b2 & 0x20) != 0); // Options
        buttons.set(Button::L3, (b2 & 0x40) != 0);
        buttons.set(Button::R3, (b2 & 0x80) != 0);
        buttons.set(Button::Home, (b3 & 0x01) != 0);
        buttons.set(Button::Share, (b3 & 0x04) != 0);

        let gx = i16::from_le_bytes([report[off + 16], report[off + 17]]) as f32 * 0.061;
        let gy = i16::from_le_bytes([report[off + 18], report[off + 19]]) as f32 * 0.061;
        let gz = i16::from_le_bytes([report[off + 20], report[off + 21]]) as f32 * 0.061;

        let tp_click = (b3 & 0x02) != 0;
        let t0 = parse_sony_touch(&report[off + 33..off + 37], 1920.0, 1080.0);
        let t1 = parse_sony_touch(&report[off + 37..off + 41], 1920.0, 1080.0);

        Some(CanonicalInputState {
            buttons,
            left_stick: StickPair { x: lx, y: ly },
            right_stick: StickPair { x: rx, y: ry },
            left_trigger: lt,
            right_trigger: rt,
            gyro: Some(GyroSample {
                pitch_dps: gx,
                yaw_dps: gy,
                roll_dps: gz,
            }),
            touchpad: Some(TouchpadState {
                clicked: tp_click,
                touches: [t0, t1],
            }),
            sequence,
        })
    }
}

pub struct Ds4Driver;

impl InputDriver for Ds4Driver {
    fn driver_kind(&self) -> &'static str {
        "ds4"
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            has_left_stick: true,
            has_right_stick: true,
            has_analog_triggers: true,
            has_gyro: true,
            has_touchpad: true,
            has_rumble: true,
        }
    }

    fn parse_report(&mut self, report: &[u8], sequence: u64) -> Option<CanonicalInputState> {
        let off = match report.first().copied() {
            Some(0x01) if report.len() >= 44 => 0usize,
            Some(0x11) if report.len() >= 46 => 2usize,
            _ => return GenericHidDriver.parse_report(report, sequence),
        };

        let norm_u8 = |v: u8| ((v as f32 - 128.0) / 127.0).clamp(-1.0, 1.0);
        let lx = norm_u8(report[off + 1]);
        let ly = -norm_u8(report[off + 2]);
        let rx = norm_u8(report[off + 3]);
        let ry = -norm_u8(report[off + 4]);
        let lt = report[off + 8] as f32 / 255.0;
        let rt = report[off + 9] as f32 / 255.0;

        let mut buttons = ButtonSet::EMPTY;
        let b1 = report[off + 5];
        let b2 = report[off + 6];
        let b3 = report[off + 7];
        apply_hat_dpad(&mut buttons, b1 & 0x0F);

        buttons.set(Button::West, (b1 & 0x10) != 0);
        buttons.set(Button::South, (b1 & 0x20) != 0);
        buttons.set(Button::East, (b1 & 0x40) != 0);
        buttons.set(Button::North, (b1 & 0x80) != 0);

        buttons.set(Button::L1, (b2 & 0x01) != 0);
        buttons.set(Button::R1, (b2 & 0x02) != 0);
        buttons.set(Button::L2, (b2 & 0x04) != 0 || lt > 0.25);
        buttons.set(Button::R2, (b2 & 0x08) != 0 || rt > 0.25);
        buttons.set(Button::Select, (b2 & 0x10) != 0);
        buttons.set(Button::Start, (b2 & 0x20) != 0);
        buttons.set(Button::L3, (b2 & 0x40) != 0);
        buttons.set(Button::R3, (b2 & 0x80) != 0);
        buttons.set(Button::Home, (b3 & 0x01) != 0);

        let gx = i16::from_le_bytes([report[off + 13], report[off + 14]]) as f32 * 0.061;
        let gy = i16::from_le_bytes([report[off + 15], report[off + 16]]) as f32 * 0.061;
        let gz = i16::from_le_bytes([report[off + 17], report[off + 18]]) as f32 * 0.061;

        let tp_click = (b3 & 0x02) != 0;
        let t0 = parse_sony_touch(&report[off + 35..off + 39], 1920.0, 943.0);
        let t1 = parse_sony_touch(&report[off + 39..off + 43], 1920.0, 943.0);

        Some(CanonicalInputState {
            buttons,
            left_stick: StickPair { x: lx, y: ly },
            right_stick: StickPair { x: rx, y: ry },
            left_trigger: lt,
            right_trigger: rt,
            gyro: Some(GyroSample {
                pitch_dps: gx,
                yaw_dps: gy,
                roll_dps: gz,
            }),
            touchpad: Some(TouchpadState {
                clicked: tp_click,
                touches: [t0, t1],
            }),
            sequence,
        })
    }
}

pub struct XboxDriver;

impl InputDriver for XboxDriver {
    fn driver_kind(&self) -> &'static str {
        "xbox"
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            has_left_stick: true,
            has_right_stick: true,
            has_analog_triggers: true,
            has_gyro: false,
            has_touchpad: false,
            has_rumble: true,
        }
    }

    fn parse_report(&mut self, report: &[u8], sequence: u64) -> Option<CanonicalInputState> {
        // Standard Xbox HID report (>= 16 bytes)
        if report.len() >= 16 {
            let norm_u16 = |lo: u8, hi: u8| -> f32 {
                (u16::from_le_bytes([lo, hi]) as f32 / 32767.5 - 1.0).clamp(-1.0, 1.0)
            };
            let lx = norm_u16(report[1], report[2]);
            let ly = -norm_u16(report[3], report[4]);
            let rx = norm_u16(report[5], report[6]);
            let ry = -norm_u16(report[7], report[8]);

            let lt = (u16::from_le_bytes([report[9], report[10]]) as f32 / 1023.0).clamp(0.0, 1.0);
            let rt =
                (u16::from_le_bytes([report[11], report[12]]) as f32 / 1023.0).clamp(0.0, 1.0);

            let mut buttons = ButtonSet::EMPTY;
            let hat = report[13] & 0x0F;
            if hat > 0 {
                apply_hat_dpad(&mut buttons, hat.saturating_sub(1));
            }
            let b1 = report[14];
            let b2 = report[15];
            buttons.set(Button::South, (b1 & 0x01) != 0);
            buttons.set(Button::East, (b1 & 0x02) != 0);
            buttons.set(Button::West, (b1 & 0x08) != 0);
            buttons.set(Button::North, (b1 & 0x10) != 0);
            buttons.set(Button::L1, (b1 & 0x40) != 0);
            buttons.set(Button::R1, (b1 & 0x80) != 0);
            buttons.set(Button::Select, (b2 & 0x04) != 0);
            buttons.set(Button::Start, (b2 & 0x08) != 0);
            buttons.set(Button::L3, (b2 & 0x20) != 0);
            buttons.set(Button::R3, (b2 & 0x40) != 0);
            buttons.set(Button::L2, lt > 0.25);
            buttons.set(Button::R2, rt > 0.25);

            return Some(CanonicalInputState {
                buttons,
                left_stick: StickPair { x: lx, y: ly },
                right_stick: StickPair { x: rx, y: ry },
                left_trigger: lt,
                right_trigger: rt,
                gyro: None,
                touchpad: None,
                sequence,
            });
        }
        GenericHidDriver.parse_report(report, sequence)
    }
}

pub struct GenericHidDriver;

impl InputDriver for GenericHidDriver {
    fn driver_kind(&self) -> &'static str {
        "generic-hid"
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            has_left_stick: true,
            has_right_stick: true,
            has_analog_triggers: false,
            has_gyro: false,
            has_touchpad: false,
            has_rumble: false,
        }
    }

    fn parse_report(&mut self, report: &[u8], sequence: u64) -> Option<CanonicalInputState> {
        if report.len() < 8 {
            return None;
        }
        let mut buttons = ButtonSet::EMPTY;
        let b1 = report[1];
        let b2 = report[2];
        let hat = report[3] & 0x0F;

        buttons.set(Button::South, (b1 & 0x01) != 0);
        buttons.set(Button::East, (b1 & 0x02) != 0);
        buttons.set(Button::West, (b1 & 0x04) != 0);
        buttons.set(Button::North, (b1 & 0x08) != 0);
        buttons.set(Button::L1, (b1 & 0x10) != 0);
        buttons.set(Button::R1, (b1 & 0x20) != 0);
        buttons.set(Button::L2, (b1 & 0x40) != 0);
        buttons.set(Button::R2, (b1 & 0x80) != 0);

        buttons.set(Button::Select, (b2 & 0x01) != 0);
        buttons.set(Button::Start, (b2 & 0x02) != 0);
        buttons.set(Button::L3, (b2 & 0x04) != 0);
        buttons.set(Button::R3, (b2 & 0x08) != 0);
        buttons.set(Button::Home, (b2 & 0x10) != 0);

        apply_hat_dpad(&mut buttons, hat);

        let norm_u8 = |v: u8| ((v as f32 - 128.0) / 127.0).clamp(-1.0, 1.0);
        let lx = norm_u8(report[4]);
        let ly = -norm_u8(report[5]);
        let rx = norm_u8(report[6]);
        let ry = -norm_u8(report[7]);

        Some(CanonicalInputState {
            buttons,
            left_stick: StickPair { x: lx, y: ly },
            right_stick: StickPair { x: rx, y: ry },
            left_trigger: if buttons.contains(Button::L2) { 1.0 } else { 0.0 },
            right_trigger: if buttons.contains(Button::R2) { 1.0 } else { 0.0 },
            gyro: None,
            touchpad: None,
            sequence,
        })
    }
}

fn parse_simple_16bit_sticks(report: &[u8], sequence: u64) -> Option<CanonicalInputState> {
    let mut buttons = ButtonSet::EMPTY;
    let b1 = report[1];
    let b2 = report[2];
    let hat = report[3] & 0x0F;

    buttons.set(Button::South, (b1 & 0x01) != 0);
    buttons.set(Button::East, (b1 & 0x02) != 0);
    buttons.set(Button::West, (b1 & 0x04) != 0);
    buttons.set(Button::North, (b1 & 0x08) != 0);
    buttons.set(Button::L1, (b1 & 0x10) != 0);
    buttons.set(Button::R1, (b1 & 0x20) != 0);
    buttons.set(Button::L2, (b1 & 0x40) != 0);
    buttons.set(Button::R2, (b1 & 0x80) != 0);

    buttons.set(Button::Select, (b2 & 0x01) != 0);
    buttons.set(Button::Start, (b2 & 0x02) != 0);
    buttons.set(Button::L3, (b2 & 0x04) != 0);
    buttons.set(Button::R3, (b2 & 0x08) != 0);
    buttons.set(Button::Home, (b2 & 0x10) != 0);
    buttons.set(Button::Share, (b2 & 0x20) != 0);

    apply_hat_dpad(&mut buttons, hat);

    let lx = u16::from_le_bytes([report[4], report[5]]) as f32 / 32767.5 - 1.0;
    let ly = -(u16::from_le_bytes([report[6], report[7]]) as f32 / 32767.5 - 1.0);
    let rx = u16::from_le_bytes([report[8], report[9]]) as f32 / 32767.5 - 1.0;
    let ry = -(u16::from_le_bytes([report[10], report[11]]) as f32 / 32767.5 - 1.0);

    Some(CanonicalInputState {
        buttons,
        left_stick: StickPair {
            x: lx.clamp(-1.0, 1.0),
            y: ly.clamp(-1.0, 1.0),
        },
        right_stick: StickPair {
            x: rx.clamp(-1.0, 1.0),
            y: ry.clamp(-1.0, 1.0),
        },
        left_trigger: if buttons.contains(Button::L2) { 1.0 } else { 0.0 },
        right_trigger: if buttons.contains(Button::R2) { 1.0 } else { 0.0 },
        gyro: None,
        touchpad: None,
        sequence,
    })
}

fn decode_switch_12bit_stick(data: &[u8]) -> (f32, f32) {
    let raw_x = (data[0] as u16) | (((data[1] & 0x0F) as u16) << 8);
    let raw_y = ((data[1] >> 4) as u16) | ((data[2] as u16) << 4);
    let norm_x = ((raw_x as f32 - 2048.0) / 1600.0).clamp(-1.0, 1.0);
    let norm_y = ((raw_y as f32 - 2048.0) / 1600.0).clamp(-1.0, 1.0);
    (norm_x, norm_y)
}

fn parse_sony_touch(slice: &[u8], max_x: f32, max_y: f32) -> TouchPoint {
    let active = (slice[0] & 0x80) == 0;
    let tracking_id = (slice[0] & 0x7F) as u16;
    let raw_x = ((slice[2] & 0x0F) as u16) << 8 | (slice[1] as u16);
    let raw_y = ((slice[3] as u16) << 4) | ((slice[2] >> 4) as u16);
    TouchPoint {
        active,
        tracking_id,
        x: (raw_x as f32 / max_x).clamp(0.0, 1.0),
        y: (raw_y as f32 / max_y).clamp(0.0, 1.0),
    }
}

fn apply_hat_dpad(buttons: &mut ButtonSet, hat: u8) {
    match hat {
        0 => buttons.set(Button::DpadUp, true),
        1 => {
            buttons.set(Button::DpadUp, true);
            buttons.set(Button::DpadRight, true);
        }
        2 => buttons.set(Button::DpadRight, true),
        3 => {
            buttons.set(Button::DpadRight, true);
            buttons.set(Button::DpadDown, true);
        }
        4 => buttons.set(Button::DpadDown, true),
        5 => {
            buttons.set(Button::DpadDown, true);
            buttons.set(Button::DpadLeft, true);
        }
        6 => buttons.set(Button::DpadLeft, true),
        7 => {
            buttons.set(Button::DpadLeft, true);
            buttons.set(Button::DpadUp, true);
        }
        _ => {}
    }
}
