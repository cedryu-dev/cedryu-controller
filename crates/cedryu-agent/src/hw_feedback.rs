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
use hidapi::HidApi;

const VID_SONY: u16 = 0x054C;
const PID_DUALSENSE: u16 = 0x0CE6;
const PID_DUALSENSE_EDGE: u16 = 0x0DF2;

const VID_NINTENDO: u16 = 0x057E;
const PID_SWITCH_PRO: u16 = 0x2009;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RawTriggerEffect {
    /// 0=Off, 1=Continuous, 2=WeaponSection, 3=Vibration
    pub mode: u8,
    pub start_pos: u8,
    pub end_pos: u8,
    pub force: u8,
    pub frequency: u8,
}

impl Default for RawTriggerEffect {
    fn default() -> Self {
        Self {
            mode: 0,
            start_pos: 40,
            end_pos: 160,
            force: 180,
            frequency: 30,
        }
    }
}

#[cfg(windows)]
mod xinput_ffi {
    use std::ffi::c_void;

    #[repr(C)]
    pub struct XInputVibration {
        pub left_motor_speed: u16,
        pub right_motor_speed: u16,
    }

    type SetStateFn = unsafe extern "system" fn(u32, *const XInputVibration) -> u32;

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryA(name: *const u8) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, proc_name: *const u8) -> *mut c_void;
    }

    pub struct XInputLoader {
        set_state: Option<SetStateFn>,
    }

    impl XInputLoader {
        pub fn new() -> Self {
            let dlls = [
                b"xinput1_4.dll\0".as_slice(),
                b"xinput1_3.dll\0".as_slice(),
                b"xinput9_1_0.dll\0".as_slice(),
            ];
            for dll in dlls {
                unsafe {
                    let h = LoadLibraryA(dll.as_ptr());
                    if !h.is_null() {
                        let p = GetProcAddress(h, b"XInputSetState\0".as_ptr());
                        if !p.is_null() {
                            let f: SetStateFn = std::mem::transmute(p);
                            return Self { set_state: Some(f) };
                        }
                    }
                }
            }
            Self { set_state: None }
        }

        pub fn set_rumble(&self, left: u8, right: u8) -> Result<usize, String> {
            let Some(f) = self.set_state else {
                return Err("系統找不到 XInput DLL".to_string());
            };
            let vib = XInputVibration {
                left_motor_speed: (left as u16) * 257,
                right_motor_speed: (right as u16) * 257,
            };
            let mut connected_count = 0usize;
            for slot in 0..4u32 {
                let res = unsafe { f(slot, &vib) };
                if res == 0 {
                    connected_count += 1;
                }
            }
            if connected_count == 0 {
                Err("未偵測到實體 XInput (Xbox) 手把".to_string())
            } else {
                Ok(connected_count)
            }
        }
    }
}

pub struct HardwareFeedbackHub {
    hid: Option<HidApi>,
    #[cfg(windows)]
    xinput: xinput_ffi::XInputLoader,
    switch_pkt_counter: u8,
    switch_rumble_enabled: bool,
}

impl HardwareFeedbackHub {
    pub fn new() -> Self {
        Self {
            hid: HidApi::new().ok(),
            #[cfg(windows)]
            xinput: xinput_ffi::XInputLoader::new(),
            switch_pkt_counter: 0,
            switch_rumble_enabled: false,
        }
    }

    pub fn scan_connected(&mut self) -> Vec<String> {
        let mut found = Vec::new();
        #[cfg(windows)]
        {
            if let Ok(cnt) = self.xinput.set_rumble(0, 0) {
                found.push(format!("Xbox / XInput ({cnt} 支)"));
            }
        }
        if let Some(api) = self.hid.as_mut() {
            let _ = api.refresh_devices();
            for dev in api.device_list() {
                match (dev.vendor_id(), dev.product_id()) {
                    (VID_SONY, PID_DUALSENSE) => {
                        let conn = if dev.interface_number() == -1 { "BT" } else { "USB" };
                        let tag = format!("DualSense ({conn})");
                        if !found.contains(&tag) {
                            found.push(tag);
                        }
                    }
                    (VID_SONY, PID_DUALSENSE_EDGE) => {
                        let conn = if dev.interface_number() == -1 { "BT" } else { "USB" };
                        let tag = format!("DualSense Edge ({conn})");
                        if !found.contains(&tag) {
                            found.push(tag);
                        }
                    }
                    (VID_NINTENDO, PID_SWITCH_PRO) => {
                        let tag = "Switch Pro Controller".to_string();
                        if !found.contains(&tag) {
                            found.push(tag);
                        }
                    }
                    _ => {}
                }
            }
        }
        found
    }

    pub fn send_xbox(&self, left_grip: u8, right_grip: u8) -> Result<String, String> {
        #[cfg(windows)]
        {
            let cnt = self.xinput.set_rumble(left_grip, right_grip)?;
            Ok(format!(
                "已實體寫入 Xbox XInput ({cnt} 支) · L:{left_grip} R:{right_grip}"
            ))
        }
        #[cfg(not(windows))]
        {
            let _ = (left_grip, right_grip);
            Err("XInput 僅支援 Windows".to_string())
        }
    }

    pub fn send_dualsense(
        &mut self,
        rumble_left: u8,
        rumble_right: u8,
        rgb: [u8; 3],
        player_led: u8,
        lt: RawTriggerEffect,
        rt: RawTriggerEffect,
    ) -> Result<String, String> {
        let Some(api) = self.hid.as_mut() else {
            return Err("HID API 初始化失敗".to_string());
        };
        let _ = api.refresh_devices();

        let target = api
            .device_list()
            .find(|d| {
                d.vendor_id() == VID_SONY
                    && (d.product_id() == PID_DUALSENSE || d.product_id() == PID_DUALSENSE_EDGE)
                    && (d.interface_number() == 3 || d.interface_number() == -1 || d.usage_page() == 1)
            })
            .map(|d| (d.path().to_owned(), d.interface_number() == -1));

        let Some((path, is_bt)) = target else {
            return Err("未偵測到實體 DualSense 手把".to_string());
        };

        let dev = api
            .open_path(&path)
            .map_err(|e| format!("無法開啟 DualSense HID: {e}"))?;

        if is_bt {
            let report = build_dualsense_bt_report(rumble_left, rumble_right, rgb, player_led, lt, rt);
            dev.write(&report)
                .map_err(|e| format!("藍牙寫入失敗: {e}"))?;
            Ok(format!(
                "已實體寫入 DualSense (BT 0x31) · L:{rumble_left} R:{rumble_right} RGB:#{:02X}{:02X}{:02X}",
                rgb[0], rgb[1], rgb[2]
            ))
        } else {
            let report = build_dualsense_usb_report(rumble_left, rumble_right, rgb, player_led, lt, rt);
            dev.write(&report)
                .map_err(|e| format!("USB 寫入失敗: {e}"))?;
            Ok(format!(
                "已實體寫入 DualSense (USB 0x02) · L:{rumble_left} R:{rumble_right} RGB:#{:02X}{:02X}{:02X}",
                rgb[0], rgb[1], rgb[2]
            ))
        }
    }

    pub fn send_switch_pro(
        &mut self,
        left_amp: u8,
        left_freq_hz: u16,
        right_amp: u8,
        right_freq_hz: u16,
        home_led_pct: u8,
        player_led: u8,
        update_leds: bool,
    ) -> Result<String, String> {
        let Some(api) = self.hid.as_mut() else {
            return Err("HID API 初始化失敗".to_string());
        };
        let _ = api.refresh_devices();

        let target = api
            .device_list()
            .find(|d| d.vendor_id() == VID_NINTENDO && d.product_id() == PID_SWITCH_PRO)
            .map(|d| d.path().to_owned());

        let Some(path) = target else {
            self.switch_rumble_enabled = false;
            return Err("未偵測到實體 Switch Pro 手把".to_string());
        };

        let dev = api
            .open_path(&path)
            .map_err(|e| format!("無法開啟 Switch Pro HID: {e}"))?;

        if !self.switch_rumble_enabled {
            let mut enable_pkt = [0u8; 49];
            enable_pkt[0] = 0x01;
            enable_pkt[1] = self.next_switch_counter();
            enable_pkt[2..10].copy_from_slice(&[0x00, 0x01, 0x40, 0x40, 0x00, 0x01, 0x40, 0x40]);
            enable_pkt[10] = 0x48; // Enable vibration subcommand
            enable_pkt[11] = 0x01;
            let _ = dev.write(&enable_pkt);
            self.switch_rumble_enabled = true;
        }

        let left_enc = encode_hd_rumble(left_freq_hz as f32, left_amp as f32 / 255.0);
        let right_enc = encode_hd_rumble(right_freq_hz as f32, right_amp as f32 / 255.0);

        let mut rumble_pkt = [0u8; 10];
        rumble_pkt[0] = 0x10;
        rumble_pkt[1] = self.next_switch_counter();
        rumble_pkt[2..6].copy_from_slice(&left_enc);
        rumble_pkt[6..10].copy_from_slice(&right_enc);
        dev.write(&rumble_pkt)
            .map_err(|e| format!("Switch Pro HD 震動寫入失敗: {e}"))?;

        if update_leds {
            // Player LEDs (Subcommand 0x30)
            let mut pled = [0u8; 49];
            pled[0] = 0x01;
            pled[1] = self.next_switch_counter();
            pled[2..6].copy_from_slice(&left_enc);
            pled[6..10].copy_from_slice(&right_enc);
            pled[10] = 0x30;
            pled[11] = match player_led {
                1 => 0x01,
                2 => 0x03,
                3 => 0x07,
                4.. => 0x0F,
                _ => 0x00,
            };
            let _ = dev.write(&pled);

            // Home Ring LED (Subcommand 0x38)
            let intensity = ((home_led_pct as f32 / 100.0) * 15.0).round().clamp(0.0, 15.0) as u8;
            let mut hled = [0u8; 49];
            hled[0] = 0x01;
            hled[1] = self.next_switch_counter();
            hled[2..6].copy_from_slice(&left_enc);
            hled[6..10].copy_from_slice(&right_enc);
            hled[10] = 0x38;
            hled[11] = 0x01; // 1 mini cycle, base duration
            hled[12] = (intensity << 4) | 0x00;
            hled[13] = (intensity << 4) | 0x00;
            let _ = dev.write(&hled);
        }

        Ok(format!(
            "已實體寫入 Switch Pro (HID 0x10) · L:{left_amp}@{left_freq_hz}Hz R:{right_amp}@{right_freq_hz}Hz"
        ))
    }

    pub fn stop_all_rumble(&mut self) {
        let _ = self.send_xbox(0, 0);
        let _ = self.send_dualsense(
            0,
            0,
            [47, 118, 246],
            1,
            RawTriggerEffect::default(),
            RawTriggerEffect::default(),
        );
        let _ = self.send_switch_pro(0, 160, 0, 320, 85, 1, false);
    }

    fn next_switch_counter(&mut self) -> u8 {
        let c = self.switch_pkt_counter & 0x0F;
        self.switch_pkt_counter = self.switch_pkt_counter.wrapping_add(1) & 0x0F;
        c
    }
}

fn encode_player_led_mask(slot: u8) -> u8 {
    match slot {
        1 => 0x04,
        2 => 0x0A,
        3 => 0x15,
        4 => 0x1B,
        5.. => 0x1F,
        _ => 0x00,
    }
}

fn encode_trigger_block(cfg: RawTriggerEffect) -> [u8; 11] {
    let mut b = [0u8; 11];
    match cfg.mode {
        1 => {
            b[0] = 0x01;
            b[1] = cfg.start_pos;
            b[2] = cfg.force;
        }
        2 => {
            b[0] = 0x02;
            b[1] = cfg.start_pos;
            b[2] = cfg.end_pos.max(cfg.start_pos);
            b[3] = cfg.force;
        }
        3 => {
            b[0] = 0x06;
            b[1] = cfg.frequency;
            b[2] = cfg.force;
            b[3] = cfg.start_pos;
        }
        _ => {
            b[0] = 0x05;
        }
    }
    b
}

fn build_dualsense_usb_report(
    rumble_left: u8,
    rumble_right: u8,
    rgb: [u8; 3],
    player_led: u8,
    lt: RawTriggerEffect,
    rt: RawTriggerEffect,
) -> [u8; 48] {
    let mut r = [0u8; 48];
    r[0] = 0x02;
    r[1] = 0x01 | 0x02 | 0x04 | 0x08;
    r[2] = 0x04 | 0x10;
    r[3] = rumble_right;
    r[4] = rumble_left;
    r[11..22].copy_from_slice(&encode_trigger_block(rt));
    r[22..33].copy_from_slice(&encode_trigger_block(lt));
    r[44] = encode_player_led_mask(player_led);
    r[45] = rgb[0];
    r[46] = rgb[1];
    r[47] = rgb[2];
    r
}

fn build_dualsense_bt_report(
    rumble_left: u8,
    rumble_right: u8,
    rgb: [u8; 3],
    player_led: u8,
    lt: RawTriggerEffect,
    rt: RawTriggerEffect,
) -> [u8; 78] {
    let mut r = [0u8; 78];
    r[0] = 0x31;
    r[1] = 0x02;
    r[2] = 0x01 | 0x02 | 0x04 | 0x08;
    r[3] = 0x04 | 0x10;
    r[4] = rumble_right;
    r[5] = rumble_left;
    r[12..23].copy_from_slice(&encode_trigger_block(rt));
    r[23..34].copy_from_slice(&encode_trigger_block(lt));
    r[45] = encode_player_led_mask(player_led);
    r[46] = rgb[0];
    r[47] = rgb[1];
    r[48] = rgb[2];
    let crc = crc32_dualsense(0xA2, &r[0..74]);
    r[74..78].copy_from_slice(&crc.to_le_bytes());
    r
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

fn encode_hd_rumble(freq_hz: f32, amp: f32) -> [u8; 4] {
    if amp <= 0.01 {
        return [0x00, 0x01, 0x40, 0x40];
    }
    let f = freq_hz.clamp(40.875885, 1252.5723);
    let a = amp.clamp(0.0, 1.0);

    let encoded_hex_freq = ((f / 10.0).log2() * 32.0).round() as i32;
    let hf = ((encoded_hex_freq - 0x60).max(0) * 4) as u16;
    let lf = (encoded_hex_freq - 0x40).clamp(1, 0x7F) as u8;

    let encoded_hex_amp: u8 = if a > 0.23 {
        ((a * 8.7).log2() * 32.0).round().clamp(0.0, 100.0) as u8
    } else if a > 0.12 {
        ((a * 17.0).log2() * 16.0).round().clamp(0.0, 100.0) as u8
    } else {
        ((a * 32.0).log2() * 16.0).round().clamp(0.0, 100.0) as u8
    };

    let hf_amp = encoded_hex_amp.saturating_mul(2);
    let lf_amp = (encoded_hex_amp >> 1).saturating_add(0x40);

    let b0 = (hf & 0xFF) as u8;
    let b1 = hf_amp.wrapping_add(((hf >> 8) & 0xFF) as u8);
    let b2 = lf | ((encoded_hex_amp & 1) << 7);
    let b3 = lf_amp;
    [b0, b1, b2, b3]
}