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
#![allow(dead_code)]
//! DualSense / DualSense Edge 完整 HID Output Report 產生器
//! 支援自適應扳機、左右馬達震動、RGB 燈條與玩家指示燈 (USB 0x02 / BT 0x31 + CRC-32)

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AdaptiveTriggerMode {
    #[default]
    Off,
    ContinuousResistance,
    SectionWeapon,
    Vibration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdaptiveTriggerConfig {
    pub mode: AdaptiveTriggerMode,
    pub start_pos: u8,
    pub end_pos: u8,
    pub force: u8,
    pub frequency: u8,
}

impl Default for AdaptiveTriggerConfig {
    fn default() -> Self {
        Self {
            mode: AdaptiveTriggerMode::Off,
            start_pos: 40,
            end_pos: 160,
            force: 180,
            frequency: 30,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DualSenseFeedback {
    pub left_trigger: AdaptiveTriggerConfig,
    pub right_trigger: AdaptiveTriggerConfig,
    /// 左馬達 (低頻重震動 0..=255)
    pub rumble_left: u8,
    /// 右馬達 (高頻細震動 0..=255)
    pub rumble_right: u8,
    /// 觸控板兩側 RGB 燈條
    pub lightbar_rgb: [u8; 3],
    /// 玩家指示燈 (0=關, 1..=4=單燈, 5=全亮)
    pub player_led: u8,
}

impl Default for DualSenseFeedback {
    fn default() -> Self {
        Self {
            left_trigger: AdaptiveTriggerConfig::default(),
            right_trigger: AdaptiveTriggerConfig::default(),
            rumble_left: 0,
            rumble_right: 0,
            lightbar_rgb: [47, 118, 246],
            player_led: 1,
        }
    }
}

fn encode_player_led_mask(slot: u8) -> u8 {
    match slot {
        1 => 0x04,       // 中央單燈
        2 => 0x0A,       // 兩側雙燈
        3 => 0x15,       // 三燈
        4 => 0x1B,       // 四燈
        5.. => 0x1F,     // 五燈全亮
        _ => 0x00,       // 關閉
    }
}

fn encode_trigger_block(cfg: &AdaptiveTriggerConfig) -> [u8; 11] {
    let mut b = [0u8; 11];
    match cfg.mode {
        AdaptiveTriggerMode::Off => {
            b[0] = 0x05;
        }
        AdaptiveTriggerMode::ContinuousResistance => {
            b[0] = 0x01;
            b[1] = cfg.start_pos;
            b[2] = cfg.force;
        }
        AdaptiveTriggerMode::SectionWeapon => {
            b[0] = 0x02;
            b[1] = cfg.start_pos;
            b[2] = cfg.end_pos.max(cfg.start_pos);
            b[3] = cfg.force;
        }
        AdaptiveTriggerMode::Vibration => {
            b[0] = 0x06;
            b[1] = cfg.frequency;
            b[2] = cfg.force;
            b[3] = cfg.start_pos;
        }
    }
    b
}

/// 產生完整 USB HID Output Report (48 bytes)
pub fn build_full_usb_report(fb: &DualSenseFeedback) -> [u8; 48] {
    let mut report = [0u8; 48];
    report[0] = 0x02; // USB Report ID
    report[1] = 0x01 | 0x02 | 0x04 | 0x08; // Rumble + Haptics + R/L Triggers
    report[2] = 0x04 | 0x10; // Lightbar RGB + Player LEDs

    report[3] = fb.rumble_right;
    report[4] = fb.rumble_left;

    report[11..22].copy_from_slice(&encode_trigger_block(&fb.right_trigger));
    report[22..33].copy_from_slice(&encode_trigger_block(&fb.left_trigger));

    report[44] = encode_player_led_mask(fb.player_led);
    report[45] = fb.lightbar_rgb[0];
    report[46] = fb.lightbar_rgb[1];
    report[47] = fb.lightbar_rgb[2];
    report
}

/// 產生完整藍牙 HID Output Report (78 bytes，尾端含 DualSense CRC-32)
pub fn build_full_bt_report(fb: &DualSenseFeedback) -> [u8; 78] {
    let mut report = [0u8; 78];
    report[0] = 0x31; // Bluetooth Report ID
    report[1] = 0x02; // Tag
    report[2] = 0x01 | 0x02 | 0x04 | 0x08;
    report[3] = 0x04 | 0x10;

    report[4] = fb.rumble_right;
    report[5] = fb.rumble_left;

    report[12..23].copy_from_slice(&encode_trigger_block(&fb.right_trigger));
    report[23..34].copy_from_slice(&encode_trigger_block(&fb.left_trigger));

    report[45] = encode_player_led_mask(fb.player_led);
    report[46] = fb.lightbar_rgb[0];
    report[47] = fb.lightbar_rgb[1];
    report[48] = fb.lightbar_rgb[2];

    let crc = crc32_dualsense(0xA2, &report[0..74]);
    report[74..78].copy_from_slice(&crc.to_le_bytes());
    report
}

pub fn build_usb_report(left: &AdaptiveTriggerConfig, right: &AdaptiveTriggerConfig) -> [u8; 48] {
    build_full_usb_report(&DualSenseFeedback {
        left_trigger: *left,
        right_trigger: *right,
        ..Default::default()
    })
}

pub fn build_bt_report(left: &AdaptiveTriggerConfig, right: &AdaptiveTriggerConfig) -> [u8; 78] {
    build_full_bt_report(&DualSenseFeedback {
        left_trigger: *left,
        right_trigger: *right,
        ..Default::default()
    })
}

fn crc32_dualsense(seed: u8, data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &byte in std::iter::once(&seed).chain(data.iter()) {
        crc ^= byte as u32;
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}