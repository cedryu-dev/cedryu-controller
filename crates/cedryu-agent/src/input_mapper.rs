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
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

pub const BTN_COUNT: usize = 18;

// Index layout matches PadButton order:
// 0:Lt, 1:Lb, 2:Rt, 3:Rb, 4:DpadUp, 5:DpadDown, 6:DpadLeft, 7:DpadRight,
// 8:LStick, 9:RStick, 10:View, 11:Home, 12:Menu, 13:Touchpad,
// 14:South, 15:East, 16:West, 17:North

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapperStyle {
    Xbox,
    PlayStation,
    SwitchPro,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MappedCat {
    Gamepad,
    Keyboard,
    Mouse,
    Disabled,
}

#[derive(Debug, Clone)]
pub struct MappedRule {
    pub category: MappedCat,
    pub value: String,
    pub turbo: bool,
    pub turbo_hz: u8,
    pub toggle: bool,
}

impl Default for MappedRule {
    fn default() -> Self {
        Self {
            category: MappedCat::Disabled,
            value: String::new(),
            turbo: false,
            turbo_hz: 15,
            toggle: false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct TriggerRule {
    pub soft_pull: f32,
    pub full_pull: f32,
    pub hair_trigger: bool,
    pub full_pull_action: String,
}

impl Default for TriggerRule {
    fn default() -> Self {
        Self {
            soft_pull: 0.30,
            full_pull: 0.90,
            hair_trigger: false,
            full_pull_action: "Left Click".to_string(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct MapperConfig {
    pub enabled: bool,
    pub style: MapperStyle,
    pub deadzone: f32,
    pub cursor_speed: f32,
    pub scroll_speed: f32,
    pub rules: Vec<MappedRule>,
    pub lt_rule: TriggerRule,
    pub rt_rule: TriggerRule,
}

impl Default for MapperConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            style: MapperStyle::PlayStation,
            deadzone: 0.14,
            cursor_speed: 14.0,
            scroll_speed: 1.0,
            rules: vec![MappedRule::default(); BTN_COUNT],
            lt_rule: TriggerRule::default(),
            rt_rule: TriggerRule::default(),
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct LivePadState {
    pub connected: bool,
    pub source_name: String,
    pub buttons: [bool; BTN_COUNT],
    pub lx: f32,
    pub ly: f32,
    pub rx: f32,
    pub ry: f32,
    pub lt: f32,
    pub rt: f32,
    pub rescue_paused: bool,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct MapperTriggerEffect {
    pub mode: u8,
    pub start_pos: u8,
    pub end_pos: u8,
    pub force: u8,
    pub frequency: u8,
}

#[derive(Debug, Clone, Copy)]
pub struct FeedbackRequest {
    pub style: MapperStyle,
    pub left_rumble: u8,
    pub right_rumble: u8,
    pub ps_rgb: [u8; 3],
    pub ps_player_led: u8,
    pub ps_lt: MapperTriggerEffect,
    pub ps_rt: MapperTriggerEffect,
    pub sw_left_freq: u16,
    pub sw_right_freq: u16,
    pub sw_home_led: u8,
    pub sw_player_led: u8,
    pub update_leds: bool,
}

#[derive(Debug, Clone, Copy, Default)]
struct FeedbackState {
    left_rumble: u8,
    right_rumble: u8,
    ps_rgb: [u8; 3],
    ps_player_led: u8,
    ps_lt: MapperTriggerEffect,
    ps_rt: MapperTriggerEffect,
    sw_left_freq: u16,
    sw_right_freq: u16,
    sw_home_led: u8,
    sw_player_led: u8,
    update_leds: bool,
    active_rumble: bool,
    dirty: bool,
}

// =========================================================================
// Platform-Independent Canonical Key Model (Windows VK & Linux evdev)
// =========================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanonicalKey {
    A, B, C, D, E, F, G, H, I, J, K, L, M,
    N, O, P, Q, R, S, T, U, V, W, X, Y, Z,
    Num0, Num1, Num2, Num3, Num4, Num5, Num6, Num7, Num8, Num9,
    F1, F2, F3, F4, F5, F6, F7, F8, F9, F10, F11, F12,
    Space, Enter, Esc, Tab, Backspace,
    LShift, LCtrl, LAlt, LSuper, RSuper, CapsLock,
    Up, Down, Left, Right,
    BrowserBack, BrowserForward,
    Delete, Insert, Home, End, PageUp, PageDown,
    Minus, Equals, Comma, Period, Slash, Backslash,
    Semicolon, Quote, OpenBracket, CloseBracket, Backtick,
    VolumeUp, VolumeDown, VolumeMute, MediaPlayPause, PrintScreen,
}

pub fn parse_canonical_key(tok: &str) -> Option<CanonicalKey> {
    use CanonicalKey::*;
    let t = tok.trim().to_ascii_lowercase();
    if t.is_empty() {
        return None;
    }
    let normalized = t.strip_prefix("num").unwrap_or(&t);
    match normalized {
        "a" => Some(A), "b" => Some(B), "c" => Some(C), "d" => Some(D),
        "e" => Some(E), "f" => Some(F), "g" => Some(G), "h" => Some(H),
        "i" => Some(I), "j" => Some(J), "k" => Some(K), "l" => Some(L),
        "m" => Some(M), "n" => Some(N), "o" => Some(O), "p" => Some(P),
        "q" => Some(Q), "r" => Some(R), "s" => Some(S), "t" => Some(T),
        "u" => Some(U), "v" => Some(V), "w" => Some(W), "x" => Some(X),
        "y" => Some(Y), "z" => Some(Z),
        "0" => Some(Num0), "1" => Some(Num1), "2" => Some(Num2), "3" => Some(Num3),
        "4" => Some(Num4), "5" => Some(Num5), "6" => Some(Num6), "7" => Some(Num7),
        "8" => Some(Num8), "9" => Some(Num9),
        "f1" => Some(F1), "f2" => Some(F2), "f3" => Some(F3), "f4" => Some(F4),
        "f5" => Some(F5), "f6" => Some(F6), "f7" => Some(F7), "f8" => Some(F8),
        "f9" => Some(F9), "f10" => Some(F10), "f11" => Some(F11), "f12" => Some(F12),
        "space" | "空白" | "空白鍵" => Some(Space),
        "enter" | "return" | "確認" => Some(Enter),
        "esc" | "escape" | "取消" => Some(Esc),
        "tab" => Some(Tab),
        "backspace" | "bksp" => Some(Backspace),
        "shift" | "lshift" => Some(LShift),
        "ctrl" | "control" | "lctrl" => Some(LCtrl),
        "alt" | "lalt" => Some(LAlt),
        "win" | "windows" | "winkey" | "lwin" | "super" | "lsuper" | "meta" | "cmd" | "command" | "視窗" | "視窗鍵" => Some(LSuper),
        "rwin" | "rsuper" => Some(RSuper),
        "capslock" | "caps" => Some(CapsLock),
        "up" | "up arrow" | "arrowup" => Some(Up),
        "down" | "down arrow" | "arrowdown" => Some(Down),
        "left" | "left arrow" | "arrowleft" => Some(Left),
        "right" | "right arrow" | "arrowright" => Some(Right),
        "browser back" | "back" => Some(BrowserBack),
        "browser forward" | "forward" => Some(BrowserForward),
        "delete" | "del" => Some(Delete),
        "insert" | "ins" => Some(Insert),
        "home" => Some(Home),
        "end" => Some(End),
        "pageup" | "pgup" => Some(PageUp),
        "pagedown" | "pgdn" => Some(PageDown),
        "minus" | "-" => Some(Minus),
        "equals" | "plus" | "=" => Some(Equals),
        "comma" | "," => Some(Comma),
        "period" | "." => Some(Period),
        "slash" | "/" => Some(Slash),
        "backslash" | "\\" => Some(Backslash),
        "semicolon" | ";" => Some(Semicolon),
        "quote" | "'" => Some(Quote),
        "openbracket" | "[" => Some(OpenBracket),
        "closebracket" | "]" => Some(CloseBracket),
        "backtick" | "`" => Some(Backtick),
        "volup" | "volume up" | "volumeup" => Some(VolumeUp),
        "voldown" | "volume down" | "volumedown" => Some(VolumeDown),
        "mute" | "volume mute" | "volumemute" => Some(VolumeMute),
        "play" | "playpause" | "media play" => Some(MediaPlayPause),
        "printscreen" | "prtsc" | "screenshot" => Some(PrintScreen),
        _ => {
            let first = t.split_whitespace().next()?;
            if first != t {
                return parse_canonical_key(first);
            }
            None
        }
    }
}

// =========================================================================
// OS Backends: Windows (SendInput + XInputGetStateEx) & Linux (uinput + js)
// =========================================================================

#[cfg(windows)]
mod os_io {
    use super::{CanonicalKey, LivePadState, TriggerRule, BTN_COUNT};
    use std::ffi::c_void;

    const INPUT_MOUSE: u32 = 0;
    const INPUT_KEYBOARD: u32 = 1;
    const KEYEVENTF_EXTENDEDKEY: u32 = 0x0001;
    const KEYEVENTF_KEYUP: u32 = 0x0002;
    const MOUSEEVENTF_MOVE: u32 = 0x0001;
    const MOUSEEVENTF_LEFTDOWN: u32 = 0x0002;
    const MOUSEEVENTF_LEFTUP: u32 = 0x0004;
    const MOUSEEVENTF_RIGHTDOWN: u32 = 0x0008;
    const MOUSEEVENTF_RIGHTUP: u32 = 0x0010;
    const MOUSEEVENTF_MIDDLEDOWN: u32 = 0x0020;
    const MOUSEEVENTF_MIDDLEUP: u32 = 0x0040;
    const MOUSEEVENTF_XDOWN: u32 = 0x0080;
    const MOUSEEVENTF_XUP: u32 = 0x0100;
    const MOUSEEVENTF_WHEEL: u32 = 0x0800;

    #[repr(C)]
    #[derive(Copy, Clone)]
    struct MouseInput {
        dx: i32,
        dy: i32,
        mouse_data: u32,
        dw_flags: u32,
        time: u32,
        dw_extra_info: usize,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    struct KeybdInput {
        w_vk: u16,
        w_scan: u16,
        dw_flags: u32,
        time: u32,
        dw_extra_info: usize,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    struct HardwareInput {
        u_msg: u32,
        w_param_l: u16,
        w_param_h: u16,
    }

    #[repr(C)]
    union InputUnion {
        mi: MouseInput,
        ki: KeybdInput,
        hi: HardwareInput,
    }

    #[repr(C)]
    struct Input {
        r#type: u32,
        u: InputUnion,
    }

    #[link(name = "user32")]
    extern "system" {
        fn SendInput(c_inputs: u32, p_inputs: *const Input, cb_size: i32) -> u32;
        fn MapVirtualKeyW(u_code: u32, u_map_type: u32) -> u32;
        fn FindWindowW(lp_class_name: *const u16, lp_window_name: *const u16) -> isize;
        fn IsWindowVisible(h_wnd: isize) -> i32;
        fn PostMessageW(h_wnd: isize, msg: u32, w_param: usize, l_param: isize) -> i32;
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryA(name: *const u8) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, proc_name: *const u8) -> *mut c_void;
    }

    fn canonical_to_vk(k: CanonicalKey) -> (u16, bool) {
        use CanonicalKey::*;
        match k {
            A => (0x41, false), B => (0x42, false), C => (0x43, false), D => (0x44, false),
            E => (0x45, false), F => (0x46, false), G => (0x47, false), H => (0x48, false),
            I => (0x49, false), J => (0x4A, false), K => (0x4B, false), L => (0x4C, false),
            M => (0x4D, false), N => (0x4E, false), O => (0x4F, false), P => (0x50, false),
            Q => (0x51, false), R => (0x52, false), S => (0x53, false), T => (0x54, false),
            U => (0x55, false), V => (0x56, false), W => (0x57, false), X => (0x58, false),
            Y => (0x59, false), Z => (0x5A, false),
            Num0 => (0x30, false), Num1 => (0x31, false), Num2 => (0x32, false),
            Num3 => (0x33, false), Num4 => (0x34, false), Num5 => (0x35, false),
            Num6 => (0x36, false), Num7 => (0x37, false), Num8 => (0x38, false),
            Num9 => (0x39, false),
            F1 => (0x70, false), F2 => (0x71, false), F3 => (0x72, false), F4 => (0x73, false),
            F5 => (0x74, false), F6 => (0x75, false), F7 => (0x76, false), F8 => (0x77, false),
            F9 => (0x78, false), F10 => (0x79, false), F11 => (0x7A, false), F12 => (0x7B, false),
            Space => (0x20, false),
            Enter => (0x0D, false),
            Esc => (0x1B, false),
            Tab => (0x09, false),
            Backspace => (0x08, false),
            LShift => (0x10, false),
            LCtrl => (0x11, false),
            LAlt => (0x12, false),
            LSuper => (0x5B, true),
            RSuper => (0x5C, true),
            CapsLock => (0x14, false),
            Up => (0x26, true),
            Down => (0x28, true),
            Left => (0x25, true),
            Right => (0x27, true),
            BrowserBack => (0xA6, true),
            BrowserForward => (0xA7, true),
            Delete => (0x2E, true),
            Insert => (0x2D, true),
            Home => (0x24, true),
            End => (0x23, true),
            PageUp => (0x21, true),
            PageDown => (0x22, true),
            Minus => (0xBD, false),
            Equals => (0xBB, false),
            Comma => (0xBC, false),
            Period => (0xBE, false),
            Slash => (0xBF, false),
            Backslash => (0xDC, false),
            Semicolon => (0xBA, false),
            Quote => (0xDE, false),
            OpenBracket => (0xDB, false),
            CloseBracket => (0xDD, false),
            Backtick => (0xC0, false),
            VolumeUp => (0xAF, true),
            VolumeDown => (0xAE, true),
            VolumeMute => (0xAD, true),
            MediaPlayPause => (0xB3, true),
            PrintScreen => (0x2C, true),
        }
    }

    pub struct VirtualOutput { scroll_bits: std::sync::atomic::AtomicU32 }

    impl VirtualOutput {
        pub fn set_scroll_speed(&self, speed: f32) {
            self.scroll_bits.store(
                speed.clamp(0.1, 10.0).to_bits(),
                std::sync::atomic::Ordering::Relaxed,
            );
        }
        fn scroll_scale(&self) -> f32 {
            f32::from_bits(self.scroll_bits.load(std::sync::atomic::Ordering::Relaxed))
                .clamp(0.1, 10.0)
        }
        pub fn new() -> Self {
            Self { scroll_bits: std::sync::atomic::AtomicU32::new(1.0_f32.to_bits()) }
        }

        fn send_one(&self, inp: Input) {
            unsafe {
                SendInput(1, &inp, std::mem::size_of::<Input>() as i32);
            }
        }

        pub fn mouse_move(&self, dx: i32, dy: i32) {
            if dx == 0 && dy == 0 {
                return;
            }
            self.send_one(Input {
                r#type: INPUT_MOUSE,
                u: InputUnion {
                    mi: MouseInput {
                        dx,
                        dy,
                        mouse_data: 0,
                        dw_flags: MOUSEEVENTF_MOVE,
                        time: 0,
                        dw_extra_info: 0,
                    },
                },
            });
        }

        pub fn mouse_wheel(&self, delta: i32) {
        let scroll_scale = self.scroll_scale();
            if delta == 0 {
                return;
            }
            self.send_one(Input {
                r#type: INPUT_MOUSE,
                u: InputUnion {
                    mi: MouseInput {
                        dx: 0,
                        dy: 0,
                        mouse_data: crate::input_mapper::scale_wheel_delta((((*(&delta) as f32 * scroll_scale).round() as i32) as u32) as i32),
                        dw_flags: MOUSEEVENTF_WHEEL,
                        time: 0,
                        dw_extra_info: 0,
                    },
                },
            });
        }

        pub fn mouse_button(&self, kind: u8, down: bool) {
            let (flags, data) = match (kind, down) {
                (0, true) => (MOUSEEVENTF_LEFTDOWN, 0),
                (0, false) => (MOUSEEVENTF_LEFTUP, 0),
                (1, true) => (MOUSEEVENTF_RIGHTDOWN, 0),
                (1, false) => (MOUSEEVENTF_RIGHTUP, 0),
                (2, true) => (MOUSEEVENTF_MIDDLEDOWN, 0),
                (2, false) => (MOUSEEVENTF_MIDDLEUP, 0),
                (3, true) => (MOUSEEVENTF_XDOWN, 1),
                (3, false) => (MOUSEEVENTF_XUP, 1),
                (4, true) => (MOUSEEVENTF_XDOWN, 2),
                (4, false) => (MOUSEEVENTF_XUP, 2),
                _ => return,
            };
            self.send_one(Input {
                r#type: INPUT_MOUSE,
                u: InputUnion {
                    mi: MouseInput {
                        dx: 0,
                        dy: 0,
                        mouse_data: data,
                        dw_flags: flags,
                        time: 0,
                        dw_extra_info: 0,
                    },
                },
            });
        }

        pub fn key_event(&self, key: CanonicalKey, down: bool) {
            let (vk, ext) = canonical_to_vk(key);
            let mut scan = unsafe { MapVirtualKeyW(vk as u32, 0) as u16 };
        if scan == 0 && (vk == 0x5B || vk == 0x5C) {
            scan = vk;
        }
            let mut flags = if down { 0 } else { KEYEVENTF_KEYUP };
            if ext {
                flags |= KEYEVENTF_EXTENDEDKEY;
            }
            self.send_one(Input {
                r#type: INPUT_KEYBOARD,
                u: InputUnion {
                    ki: KeybdInput {
                        w_vk: vk,
                        w_scan: scan,
                        dw_flags: flags,
                        time: 0,
                        dw_extra_info: 0,
                    },
                },
            });
        }
    }

    #[repr(C)]
    #[derive(Default, Copy, Clone)]
    struct XInputGamepad {
        w_buttons: u16,
        b_left_trigger: u8,
        b_right_trigger: u8,
        s_thumb_lx: i16,
        s_thumb_ly: i16,
        s_thumb_rx: i16,
        s_thumb_ry: i16,
    }

    #[repr(C)]
    #[derive(Default, Copy, Clone)]
    struct XInputState {
        dw_packet_number: u32,
        gamepad: XInputGamepad,
    }

    #[repr(C)]
    #[derive(Copy, Clone)]
    struct XInputVibration {
        w_left_motor_speed: u16,
        w_right_motor_speed: u16,
    }

    type GetStateFn = unsafe extern "system" fn(u32, *mut XInputState) -> u32;
    type SetStateFn = unsafe extern "system" fn(u32, *const XInputVibration) -> u32;

    pub struct XboxBackend {
        get_state: Option<GetStateFn>,
        set_state: Option<SetStateFn>,
        active_slot: u32,
    }

    impl XboxBackend {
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
                        // Prefer ordinal 100 (XInputGetStateEx) to expose Guide/Home button (0x0400)
                        let p_ex = GetProcAddress(h, 100usize as *const u8);
                        let p_std = GetProcAddress(h, b"XInputGetState\0".as_ptr());
                        let p_get = if !p_ex.is_null() { p_ex } else { p_std };
                        let p_set = GetProcAddress(h, b"XInputSetState\0".as_ptr());
                        if !p_get.is_null() {
                            return Self {
                                get_state: Some(std::mem::transmute(p_get)),
                                set_state: if !p_set.is_null() {
                                    Some(std::mem::transmute(p_set))
                                } else {
                                    None
                                },
                                active_slot: 0,
                            };
                        }
                    }
                }
            }
            Self {
                get_state: None,
                set_state: None,
                active_slot: 0,
            }
        }

        pub fn poll(
            &mut self,
            lt_rule: &TriggerRule,
            rt_rule: &TriggerRule,
            out: &mut LivePadState,
        ) -> bool {
            let Some(f) = self.get_state else {
                return false;
            };
            for slot in 0..4u32 {
                let mut st = XInputState::default();
                let res = unsafe { f(slot, &mut st) };
                if res == 0 {
                    self.active_slot = slot;
                    let gp = st.gamepad;
                    out.connected = true;
                    out.source_name = format!("Xbox XInput #{}", slot + 1);
                    out.lx = (gp.s_thumb_lx as f32 / 32767.0).clamp(-1.0, 1.0);
                    out.ly = (gp.s_thumb_ly as f32 / 32767.0).clamp(-1.0, 1.0);
                    out.rx = (gp.s_thumb_rx as f32 / 32767.0).clamp(-1.0, 1.0);
                    out.ry = (gp.s_thumb_ry as f32 / 32767.0).clamp(-1.0, 1.0);
                    out.lt = gp.b_left_trigger as f32 / 255.0;
                    out.rt = gp.b_right_trigger as f32 / 255.0;

                    let w = gp.w_buttons;
                    out.buttons = [false; BTN_COUNT];
                    out.buttons[0] = out.lt >= lt_rule.soft_pull;
                    out.buttons[1] = (w & 0x0100) != 0;
                    out.buttons[2] = out.rt >= rt_rule.soft_pull;
                    out.buttons[3] = (w & 0x0200) != 0;
                    out.buttons[4] = (w & 0x0001) != 0;
                    out.buttons[5] = (w & 0x0002) != 0;
                    out.buttons[6] = (w & 0x0004) != 0;
                    out.buttons[7] = (w & 0x0008) != 0;
                    out.buttons[8] = (w & 0x0040) != 0;
                    out.buttons[9] = (w & 0x0080) != 0;
                    out.buttons[10] = (w & 0x0020) != 0;
                    out.buttons[11] = (w & 0x0400) != 0; // Guide/Home button via XInputGetStateEx
                    out.buttons[12] = (w & 0x0010) != 0;
                    out.buttons[13] = false;
                    out.buttons[14] = (w & 0x1000) != 0;
                    out.buttons[15] = (w & 0x2000) != 0;
                    out.buttons[16] = (w & 0x4000) != 0;
                    out.buttons[17] = (w & 0x8000) != 0;
                    return true;
                }
            }
            false
        }

        pub fn set_rumble(&self, left: u8, right: u8) {
            if let Some(f) = self.set_state {
                let vib = XInputVibration {
                    w_left_motor_speed: (left as u16) * 257,
                    w_right_motor_speed: (right as u16) * 257,
                };
                unsafe {
                    let _ = f(self.active_slot, &vib);
                }
            }
        }
    }

    pub struct TouchKeyboardGuard {
        saved: Vec<(&'static str, Option<u32>)>,
    }

    impl TouchKeyboardGuard {
        const REG_KEY: &'static str = r"HKCU\Software\Microsoft\TabletTip\1.7";
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        const WM_CLOSE: u32 = 0x0010;
        const WM_SYSCOMMAND: u32 = 0x0112;
        const SC_CLOSE: usize = 0xF060;

        fn read_dword(name: &str) -> Option<u32> {
            use std::os::windows::process::CommandExt;
            let out = std::process::Command::new("reg")
                .args(["query", Self::REG_KEY, "/v", name])
                .creation_flags(Self::CREATE_NO_WINDOW)
                .output()
                .ok()?;
            if !out.status.success() {
                return None;
            }
            let txt = String::from_utf8_lossy(&out.stdout);
            for line in txt.lines() {
                if line.contains("REG_DWORD") {
                    if let Some(hex) = line.split_whitespace().last() {
                        let clean = hex.trim_start_matches("0x").trim_start_matches("0X");
                        return u32::from_str_radix(clean, 16).ok();
                    }
                }
            }
            None
        }

        fn write_dword(name: &str, val: u32) {
            use std::os::windows::process::CommandExt;
            let _ = std::process::Command::new("reg")
                .args([
                    "add",
                    Self::REG_KEY,
                    "/v",
                    name,
                    "/t",
                    "REG_DWORD",
                    "/d",
                    &val.to_string(),
                    "/f",
                ])
                .creation_flags(Self::CREATE_NO_WINDOW)
                .output();
        }

        fn delete_val(name: &str) {
            use std::os::windows::process::CommandExt;
            let _ = std::process::Command::new("reg")
                .args(["delete", Self::REG_KEY, "/v", name, "/f"])
                .creation_flags(Self::CREATE_NO_WINDOW)
                .output();
        }

        pub fn activate() -> Self {
            use std::os::windows::process::CommandExt;
            let names = [
                "EnableDesktopModeAutoInvoke",
                "TouchKeyboardTapInvoke",
                "TipbandDesiredVisibility",
                "EnableInDesktopMode",
                "GamepadKeyboardEnabled",
            ];
            let mut saved = Vec::with_capacity(names.len());
            for name in names {
                saved.push((name, Self::read_dword(name)));
                Self::write_dword(name, 0);
            }
            let _ = std::process::Command::new("reg")
                .args([
                    "add",
                    r"HKCU\Software\Microsoft\GameBar",
                    "/v",
                    "UseNexusForGameBarEnabled",
                    "/t",
                    "REG_DWORD",
                    "/d",
                    "0",
                    "/f",
                ])
                .creation_flags(Self::CREATE_NO_WINDOW)
                .output();
            let guard = Self { saved };
            guard.suppress_if_visible();
            guard
        }

        pub fn suppress_if_visible(&self) {
            #[link(name = "user32")]
            extern "system" {
                fn ShowWindow(h_wnd: isize, n_cmd_show: i32) -> i32;
                fn GetWindowRect(h_wnd: isize, lp_rect: *mut [i32; 4]) -> i32;
                fn GetWindowThreadProcessId(h_wnd: isize, lpdw_process_id: *mut u32) -> u32;
            }
            #[link(name = "kernel32")]
            extern "system" {
                fn OpenProcess(dw_desired_access: u32, b_inherit_handle: i32, dw_process_id: u32) -> isize;
                fn QueryFullProcessImageNameW(
                    h_process: isize,
                    dw_flags: u32,
                    lp_exe_name: *mut u16,
                    lpdw_size: *mut u32,
                ) -> i32;
                fn CloseHandle(h_object: isize) -> i32;
            }

            for cls in ["IPTip_Main_Window\0", "OSKMainClass\0"] {
                let wide: Vec<u16> = cls.encode_utf16().collect();
                unsafe {
                    let hwnd = FindWindowW(wide.as_ptr(), std::ptr::null());
                    if hwnd != 0 && IsWindowVisible(hwnd) != 0 {
                        let _ = ShowWindow(hwnd, 0);
                        let _ = PostMessageW(hwnd, Self::WM_SYSCOMMAND, Self::SC_CLOSE, 0);
                        let _ = PostMessageW(hwnd, Self::WM_CLOSE, 0, 0);
                    }
                }
            }

            // Dismiss Windows 11 24H2 Gamepad Keyboard (TextInputHost.exe CoreWindow)
            let core_cls: Vec<u16> = "Windows.UI.Core.CoreWindow\0".encode_utf16().collect();
            unsafe {
                let hwnd = FindWindowW(core_cls.as_ptr(), std::ptr::null());
                if hwnd != 0 && IsWindowVisible(hwnd) != 0 {
                    let mut rect = [0i32; 4];
                    if GetWindowRect(hwnd, &mut rect) != 0 {
                        let height = rect[3] - rect[1];
                        if height > 180 {
                            let mut pid = 0u32;
                            GetWindowThreadProcessId(hwnd, &mut pid);
                            if pid != 0 {
                                let hproc = OpenProcess(0x1000, 0, pid); // PROCESS_QUERY_LIMITED_INFORMATION
                                if hproc != 0 {
                                    let mut buf = [0u16; 260];
                                    let mut len = buf.len() as u32;
                                    if QueryFullProcessImageNameW(hproc, 0, buf.as_mut_ptr(), &mut len) != 0 {
                                        let exe = String::from_utf16_lossy(&buf[..len as usize]).to_ascii_lowercase();
                                        if exe.ends_with("textinputhost.exe") {
                                            let _ = ShowWindow(hwnd, 0);
                                            let _ = PostMessageW(hwnd, Self::WM_CLOSE, 0, 0);
                                        }
                                    }
                                    let _ = CloseHandle(hproc);
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    impl Drop for TouchKeyboardGuard {
        fn drop(&mut self) {
            for (name, orig) in &self.saved {
                match orig {
                    Some(v) => Self::write_dword(name, *v),
                    None => Self::delete_val(name),
                }
            }
        }
    }
}

#[cfg(target_os = "linux")]
mod os_io {
    use super::{CanonicalKey, LivePadState, TriggerRule, BTN_COUNT};
    use std::ffi::c_void;

    const O_WRONLY: i32 = 1;
    const O_RDONLY: i32 = 0;
    const O_NONBLOCK: i32 = 0x800;

    const EV_SYN: u16 = 0x00;
    const EV_KEY: u16 = 0x01;
    const EV_REL: u16 = 0x02;
    const SYN_REPORT: u16 = 0x00;
    const REL_X: u16 = 0x00;
    const REL_Y: u16 = 0x01;
    const REL_WHEEL: u16 = 0x08;

    const BTN_LEFT: u16 = 0x110;
    const BTN_RIGHT: u16 = 0x111;
    const BTN_MIDDLE: u16 = 0x112;
    const BTN_SIDE: u16 = 0x113;
    const BTN_EXTRA: u16 = 0x114;

    const UI_SET_EVBIT: usize = 0x4004_5564;
    const UI_SET_KEYBIT: usize = 0x4004_5565;
    const UI_SET_RELBIT: usize = 0x4004_5566;
    const UI_DEV_SETUP: usize = 0x405c_5503;
    const UI_DEV_CREATE: usize = 0x5501;
    const UI_DEV_DESTROY: usize = 0x5502;

    #[repr(C)]
    struct InputId {
        bustype: u16,
        vendor: u16,
        product: u16,
        version: u16,
    }

    #[repr(C)]
    struct UinputSetup {
        id: InputId,
        name: [u8; 80],
        ff_effects_max: u32,
    }

    #[repr(C)]
    struct InputEvent {
        tv_sec: isize,
        tv_usec: isize,
        r#type: u16,
        code: u16,
        value: i32,
    }

    #[repr(C)]
    #[derive(Copy, Clone, Default)]
    struct JsEvent {
        time: u32,
        value: i16,
        r#type: u8,
        number: u8,
    }

    extern "C" {
        fn open(path: *const u8, oflag: i32) -> i32;
        fn close(fd: i32) -> i32;
        fn write(fd: i32, buf: *const c_void, count: usize) -> isize;
        fn read(fd: i32, buf: *mut c_void, count: usize) -> isize;
        fn ioctl(fd: i32, request: usize, ...) -> i32;
    }

    fn canonical_to_evdev(k: CanonicalKey) -> u16 {
        use CanonicalKey::*;
        match k {
            Esc => 1, Num1 => 2, Num2 => 3, Num3 => 4, Num4 => 5, Num5 => 6,
            Num6 => 7, Num7 => 8, Num8 => 9, Num9 => 10, Num0 => 11,
            Minus => 12, Equals => 13, Backspace => 14, Tab => 15,
            Q => 16, W => 17, E => 18, R => 19, T => 20, Y => 21, U => 22, I => 23, O => 24, P => 25,
            OpenBracket => 26, CloseBracket => 27, Enter => 28, LCtrl => 29,
            A => 30, S => 31, D => 32, F => 33, G => 34, H => 35, J => 36, K => 37, L => 38,
            Semicolon => 39, Quote => 40, Backtick => 41, LShift => 42, Backslash => 43,
            Z => 44, X => 45, C => 46, V => 47, B => 48, N => 49, M => 50,
            Comma => 51, Period => 52, Slash => 53, LAlt => 56, Space => 57, CapsLock => 58,
            F1 => 59, F2 => 60, F3 => 61, F4 => 62, F5 => 63, F6 => 64,
            F7 => 65, F8 => 66, F9 => 67, F10 => 68, F11 => 87, F12 => 88,
            PrintScreen => 99, Home => 102, Up => 103, PageUp => 104,
            Left => 105, Right => 106, End => 107, Down => 108, PageDown => 109,
            Insert => 110, Delete => 111, VolumeMute => 113, VolumeDown => 114, VolumeUp => 115,
            LSuper => 125, RSuper => 126, BrowserBack => 158, BrowserForward => 159,
            MediaPlayPause => 164,
        }
    }

    pub struct VirtualOutput {
        scroll_bits: std::sync::atomic::AtomicU32,
        fd: i32,
    }

    impl VirtualOutput {
        pub fn set_scroll_speed(&self, speed: f32) {
            self.scroll_bits.store(
                speed.clamp(0.1, 10.0).to_bits(),
                std::sync::atomic::Ordering::Relaxed,
            );
        }
        fn scroll_scale(&self) -> f32 {
            f32::from_bits(self.scroll_bits.load(std::sync::atomic::Ordering::Relaxed))
                .clamp(0.1, 10.0)
        }
        pub fn new() -> Self {
            let fd = unsafe { open(b"/dev/uinput\0".as_ptr(), O_WRONLY | O_NONBLOCK) };
            if fd >= 0 {
                unsafe {
                    ioctl(fd, UI_SET_EVBIT, EV_KEY as i32);
                    ioctl(fd, UI_SET_EVBIT, EV_REL as i32);
                    for code in 1..248i32 {
                        ioctl(fd, UI_SET_KEYBIT, code);
                    }
                    for btn in [BTN_LEFT, BTN_RIGHT, BTN_MIDDLE, BTN_SIDE, BTN_EXTRA] {
                        ioctl(fd, UI_SET_KEYBIT, btn as i32);
                    }
                    ioctl(fd, UI_SET_RELBIT, REL_X as i32);
                    ioctl(fd, UI_SET_RELBIT, REL_Y as i32);
                    ioctl(fd, UI_SET_RELBIT, REL_WHEEL as i32);

                    let mut setup = UinputSetup {
                        id: InputId {
                            bustype: 0x03,
                            vendor: 0x1234,
                            product: 0x5678,
                            version: 1,
                        },
                        name: [0u8; 80],
                        ff_effects_max: 0,
                    };
                    let label = b"Cedryu Virtual Input";
                    setup.name[..label.len()].copy_from_slice(label);
                    ioctl(fd, UI_DEV_SETUP, &setup as *const UinputSetup);
                    ioctl(fd, UI_DEV_CREATE);
                }
            }
            Self { scroll_bits: std::sync::atomic::AtomicU32::new(1.0_f32.to_bits()),
                scroll_bits: std::sync::atomic::AtomicU32::new(1.0_f32.to_bits()), fd }
        }

        fn emit(&self, ev_type: u16, code: u16, value: i32) {
            if self.fd < 0 {
                return;
            }
            let ev = InputEvent {
                tv_sec: 0,
                tv_usec: 0,
                r#type: ev_type,
                code,
                value,
            };
            unsafe {
                let _ = write(
                    self.fd,
                    &ev as *const InputEvent as *const c_void,
                    std::mem::size_of::<InputEvent>(),
                );
            }
        }

        fn sync(&self) {
            self.emit(EV_SYN, SYN_REPORT, 0);
        }

        pub fn mouse_move(&self, dx: i32, dy: i32) {
            if dx == 0 && dy == 0 {
                return;
            }
            if dx != 0 {
                self.emit(EV_REL, REL_X, dx);
            }
            if dy != 0 {
                self.emit(EV_REL, REL_Y, dy);
            }
            self.sync();
        }

        pub fn mouse_wheel(&self, delta: i32) {
        let scroll_scale = self.scroll_scale();
            if delta == 0 {
                return;
            }
            let clicks = (delta / 15).clamp(-3, 3);
            if clicks != 0 {
                self.emit(EV_REL, REL_WHEEL, clicks);
                self.sync();
            }
        }

        pub fn mouse_button(&self, kind: u8, down: bool) {
            let code = match kind {
                0 => BTN_LEFT,
                1 => BTN_RIGHT,
                2 => BTN_MIDDLE,
                3 => BTN_SIDE,
                4 => BTN_EXTRA,
                _ => return,
            };
            self.emit(EV_KEY, code, if down { 1 } else { 0 });
            self.sync();
        }

        pub fn key_event(&self, key: CanonicalKey, down: bool) {
            let code = canonical_to_evdev(key);
            self.emit(EV_KEY, code, if down { 1 } else { 0 });
            self.sync();
        }
    }

    impl Drop for VirtualOutput {
        fn drop(&mut self) {
            if self.fd >= 0 {
                unsafe {
                    ioctl(self.fd, UI_DEV_DESTROY);
                    close(self.fd);
                }
            }
        }
    }

    pub struct XboxBackend {
        fd: i32,
        axes: [f32; 8],
        raw_btns: [bool; 16],
    }

    impl XboxBackend {
        pub fn new() -> Self {
            Self {
                fd: -1,
                axes: [0.0; 8],
                raw_btns: [false; 16],
            }
        }

        pub fn poll(
            &mut self,
            lt_rule: &TriggerRule,
            rt_rule: &TriggerRule,
            out: &mut LivePadState,
        ) -> bool {
            if self.fd < 0 {
                self.fd = unsafe { open(b"/dev/input/js0\0".as_ptr(), O_RDONLY | O_NONBLOCK) };
                if self.fd < 0 {
                    return false;
                }
            }
            let mut ev = JsEvent::default();
            loop {
                let n = unsafe {
                    read(
                        self.fd,
                        &mut ev as *mut JsEvent as *mut c_void,
                        std::mem::size_of::<JsEvent>(),
                    )
                };
                if n != std::mem::size_of::<JsEvent>() as isize {
                    break;
                }
                let ty = ev.r#type & 0x7F;
                if ty == 1 && (ev.number as usize) < self.raw_btns.len() {
                    self.raw_btns[ev.number as usize] = ev.value != 0;
                } else if ty == 2 && (ev.number as usize) < self.axes.len() {
                    self.axes[ev.number as usize] = (ev.value as f32 / 32767.0).clamp(-1.0, 1.0);
                }
            }
            out.connected = true;
            out.source_name = "Linux Gamepad (/dev/input/js0)".to_string();
            out.lx = self.axes[0];
            out.ly = -self.axes[1];
            out.lt = ((self.axes[2] + 1.0) * 0.5).clamp(0.0, 1.0);
            out.rx = self.axes[3];
            out.ry = -self.axes[4];
            out.rt = ((self.axes[5] + 1.0) * 0.5).clamp(0.0, 1.0);

            out.buttons = [false; BTN_COUNT];
            out.buttons[0] = out.lt >= lt_rule.soft_pull;
            out.buttons[1] = self.raw_btns[4];
            out.buttons[2] = out.rt >= rt_rule.soft_pull;
            out.buttons[3] = self.raw_btns[5];
            out.buttons[4] = self.axes[7] < -0.5;
            out.buttons[5] = self.axes[7] > 0.5;
            out.buttons[6] = self.axes[6] < -0.5;
            out.buttons[7] = self.axes[6] > 0.5;
            out.buttons[8] = self.raw_btns[9];
            out.buttons[9] = self.raw_btns[10];
            out.buttons[10] = self.raw_btns[6];
            out.buttons[11] = self.raw_btns[8];
            out.buttons[12] = self.raw_btns[7];
            out.buttons[14] = self.raw_btns[0];
            out.buttons[15] = self.raw_btns[1];
            out.buttons[16] = self.raw_btns[2];
            out.buttons[17] = self.raw_btns[3];
            true
        }

        pub fn set_rumble(&self, _left: u8, _right: u8) {}
    }

    impl Drop for XboxBackend {
        fn drop(&mut self) {
            if self.fd >= 0 {
                unsafe {
                    close(self.fd);
                }
            }
        }
    }

    pub struct TouchKeyboardGuard;
    impl TouchKeyboardGuard {
        pub fn activate() -> Self { Self }
        pub fn suppress_if_visible(&self) {}
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod os_io {
    use super::{CanonicalKey, LivePadState, TriggerRule};
    pub struct VirtualOutput { scroll_bits: std::sync::atomic::AtomicU32 }
    impl VirtualOutput {
        pub fn set_scroll_speed(&self, speed: f32) {
            self.scroll_bits.store(
                speed.clamp(0.1, 10.0).to_bits(),
                std::sync::atomic::Ordering::Relaxed,
            );
        }
        fn scroll_scale(&self) -> f32 {
            f32::from_bits(self.scroll_bits.load(std::sync::atomic::Ordering::Relaxed))
                .clamp(0.1, 10.0)
        }
        pub fn new() -> Self { Self { scroll_bits: std::sync::atomic::AtomicU32::new(1.0_f32.to_bits()) } }
        pub fn mouse_move(&self, _dx: i32, _dy: i32) {}
        pub fn mouse_wheel(&self, _delta: i32) {
        let scroll_scale = self.scroll_scale();}
        pub fn mouse_button(&self, _kind: u8, _down: bool) {}
        pub fn key_event(&self, _key: CanonicalKey, _down: bool) {}
    }
    pub struct XboxBackend;
    impl XboxBackend {
        pub fn new() -> Self {
                Self { scroll_bits: std::sync::atomic::AtomicU32::new(1.0_f32.to_bits()) } }
        pub fn poll(&mut self, _: &TriggerRule, _: &TriggerRule, _: &mut LivePadState) -> bool { false }
        pub fn set_rumble(&self, _left: u8, _right: u8) {}
    }
    pub struct TouchKeyboardGuard;
    impl TouchKeyboardGuard {
        pub fn activate() -> Self { Self }
        pub fn suppress_if_visible(&self) {}
    }
}

// =========================================================================
// Action Parsing & Emission
// =========================================================================

#[derive(Debug, Clone, PartialEq, Eq)]
enum ParsedAction {
    None,
    Keys(Vec<CanonicalKey>),
    MouseBtn(u8),
    CursorMove,
    ScrollWheel,
    StickWasd,
    RescueToggle,
}

fn parse_action(cat: MappedCat, val: &str) -> ParsedAction {
    if matches!(cat, MappedCat::Disabled | MappedCat::Gamepad) {
        return ParsedAction::None;
    }
    let lower = val.trim().to_ascii_lowercase();
    if lower.is_empty() {
        return ParsedAction::None;
    }
    match lower.as_str() {
        "rescue layer" | "rescue" | "暫停映射" => return ParsedAction::RescueToggle,
        "left click" | "l-click" => return ParsedAction::MouseBtn(0),
        "right click" | "r-click" => return ParsedAction::MouseBtn(1),
        "middle click" | "m-click" => return ParsedAction::MouseBtn(2),
        "mouse back" => return ParsedAction::MouseBtn(3),
        "mouse forward" => return ParsedAction::MouseBtn(4),
        "cursor move" => return ParsedAction::CursorMove,
        "scroll wheel" => return ParsedAction::ScrollWheel,
        "wasd" => return ParsedAction::StickWasd,
        _ => {}
    }

    if cat == MappedCat::Mouse {
        return ParsedAction::None;
    }

    let mut keys = Vec::new();
    for part in val.split('+') {
        if let Some(k) = parse_canonical_key(part) {
            keys.push(k);
        } else {
            return ParsedAction::None;
        }
    }
    if keys.is_empty() {
        ParsedAction::None
    } else {
        ParsedAction::Keys(keys)
    }
}

pub fn is_binding_valid(cat: MappedCat, val: &str) -> bool {
    parse_action(cat, val) != ParsedAction::None
}

fn emit_action(out: &os_io::VirtualOutput, action: &ParsedAction, down: bool) {
    match action {
        ParsedAction::Keys(keys) => {
            if down {
                for &k in keys {
                    out.key_event(k, true);
                }
            } else {
                for &k in keys.iter().rev() {
                    out.key_event(k, false);
                }
            }
        }
        ParsedAction::MouseBtn(b) => out.mouse_button(*b, down),
        _ => {}
    }
}

// =========================================================================
// HID Protocols: DualSense (USB/BT) & Switch Pro (USB/BT)
// =========================================================================

const VID_SONY: u16 = 0x054C;
const PID_DUALSENSE: u16 = 0x0CE6;
const PID_DUALSENSE_EDGE: u16 = 0x0DF2;
const VID_NINTENDO: u16 = 0x057E;
const PID_SWITCH_PRO: u16 = 0x2009;

fn crc32_dualsense_bt(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    let update = |crc: &mut u32, byte: u8| {
        *crc ^= byte as u32;
        for _ in 0..8 {
            if (*crc & 1) != 0 {
                *crc = (*crc >> 1) ^ 0xEDB8_8320;
            } else {
                *crc >>= 1;
            }
        }
    };
    update(&mut crc, 0xA2);
    for &b in data {
        update(&mut crc, b);
    }
    !crc
}

fn encode_ds_trigger(eff: MapperTriggerEffect) -> [u8; 11] {
    let mut b = [0u8; 11];
    match eff.mode {
        1 => {
            b[0] = 0x01;
            b[1] = eff.start_pos;
            b[2] = eff.force;
        }
        2 => {
            b[0] = 0x02;
            b[1] = eff.start_pos;
            b[2] = eff.end_pos.max(eff.start_pos.saturating_add(10));
            b[3] = eff.force;
        }
        3 => {
            b[0] = 0x06;
            b[1] = eff.start_pos;
            b[2] = eff.force;
            b[3] = eff.frequency.max(1);
        }
        _ => {
            b[0] = 0x05;
        }
    }
    b
}

fn send_dualsense_feedback(dev: &hidapi::HidDevice, is_bt: bool, fb: FeedbackState) {
    let mut payload = [0u8; 47];
    payload[0] = 0xFF; // valid_flag0: rumble + triggers
    payload[1] = 0xF7; // valid_flag1: lightbar + player LED
    payload[2] = fb.right_rumble;
    payload[3] = fb.left_rumble;

    let rt_blk = encode_ds_trigger(fb.ps_rt);
    let lt_blk = encode_ds_trigger(fb.ps_lt);
    payload[10..21].copy_from_slice(&rt_blk);
    payload[21..32].copy_from_slice(&lt_blk);

    let led_mask: u8 = match fb.ps_player_led {
        1 => 0x04,
        2 => 0x0A,
        3 => 0x15,
        4 => 0x1B,
        5.. => 0x1F,
        _ => 0x00,
    };
    payload[43] = led_mask;
    payload[44] = fb.ps_rgb[0];
    payload[45] = fb.ps_rgb[1];
    payload[46] = fb.ps_rgb[2];

    if is_bt {
        let mut buf = [0u8; 78];
        buf[0] = 0x31;
        buf[1] = 0x02;
        buf[2..49].copy_from_slice(&payload);
        let crc = crc32_dualsense_bt(&buf[..74]);
        buf[74..78].copy_from_slice(&crc.to_le_bytes());
        let _ = dev.write(&buf);
    } else {
        let mut buf = [0u8; 48];
        buf[0] = 0x02;
        buf[1..48].copy_from_slice(&payload);
        let _ = dev.write(&buf);
    }
}

fn encode_hd_rumble(amp_u8: u8, freq_hz: u16) -> [u8; 4] {
    if amp_u8 == 0 {
        return [0x00, 0x01, 0x40, 0x40];
    }
    let freq = (freq_hz as f32).clamp(41.0, 1252.0);
    let enc_f = ((freq / 10.0).log2() * 32.0).round() as i32;
    let hf: u16 = ((enc_f - 0x60).clamp(0, 0x7F) as u16) * 4;
    let lf: u8 = (enc_f - 0x40).clamp(1, 0x7F) as u8;

    let a = (amp_u8 as f32 / 255.0).clamp(0.0, 1.0);
    let enc_amp: u8 = if a > 0.23 {
        (((a * 8.7).log2() * 32.0).round() as i32).clamp(0, 0x64) as u8
    } else if a > 0.12 {
        (((a * 17.0).log2() * 16.0).round() as i32).clamp(0, 0x64) as u8
    } else {
        (((a * 32.0).log2() * 8.0).round() as i32).clamp(0, 0x64) as u8
    };
    let hf_amp: u8 = enc_amp.saturating_mul(2).min(0xC8);
    let lf_amp: u8 = (enc_amp / 2) + 0x40;

    [
        (hf & 0xFF) as u8,
        hf_amp.saturating_add(((hf >> 8) & 0x01) as u8),
        lf,
        lf_amp,
    ]
}

fn send_switch_subcmd(dev: &hidapi::HidDevice, seq: &mut u8, subcmd: u8, args: &[u8]) {
    let mut buf = [0u8; 64];
    buf[0] = 0x01;
    buf[1] = *seq & 0x0F;
    *seq = seq.wrapping_add(1);
    buf[2..10].copy_from_slice(&[0x00, 0x01, 0x40, 0x40, 0x00, 0x01, 0x40, 0x40]);
    buf[10] = subcmd;
    let n = args.len().min(36);
    buf[11..11 + n].copy_from_slice(&args[..n]);
    if dev.write(&buf).is_err() {
        let _ = dev.write(&buf[..49]);
    }
}

fn send_switch_rumble_pkt(dev: &hidapi::HidDevice, seq: &mut u8, fb: FeedbackState) {
    let mut pkt = [0u8; 64];
    pkt[0] = 0x10;
    pkt[1] = *seq & 0x0F;
    *seq = seq.wrapping_add(1);
    let left = if fb.active_rumble {
        encode_hd_rumble(fb.left_rumble, fb.sw_left_freq)
    } else {
        [0x00, 0x01, 0x40, 0x40]
    };
    let right = if fb.active_rumble {
        encode_hd_rumble(fb.right_rumble, fb.sw_right_freq)
    } else {
        [0x00, 0x01, 0x40, 0x40]
    };
    pkt[2..6].copy_from_slice(&left);
    pkt[6..10].copy_from_slice(&right);
    if dev.write(&pkt).is_err() {
        let _ = dev.write(&pkt[..10]);
    }
}

fn init_switch_pro(dev: &hidapi::HidDevice) {
    let mut seq = 0u8;
    let send_usb = |cmd_id: u8| {
        let mut buf = [0u8; 64];
        buf[0] = 0x80;
        buf[1] = cmd_id;
        let _ = dev.write(&buf);
        thread::sleep(Duration::from_millis(45));
    };
    send_usb(0x02);
    send_usb(0x04);

    send_switch_subcmd(dev, &mut seq, 0x03, &[0x30]);
    thread::sleep(Duration::from_millis(30));
    send_switch_subcmd(dev, &mut seq, 0x48, &[0x01]);
    thread::sleep(Duration::from_millis(30));
    send_switch_subcmd(dev, &mut seq, 0x30, &[0x01]);
    thread::sleep(Duration::from_millis(20));
}

fn parse_dualsense_packet(buf: &[u8], out: &mut LivePadState) -> bool {
    if buf.len() < 10 {
        return false;
    }
    let (lx, ly, rx, ry, l2, r2, b0, b1, b2) = if buf[0] == 0x01 && buf.len() >= 11 {
        (buf[1], buf[2], buf[3], buf[4], buf[5], buf[6], buf[8], buf[9], buf[10])
    } else if buf[0] == 0x31 && buf.len() >= 12 {
        (buf[2], buf[3], buf[4], buf[5], buf[6], buf[7], buf[9], buf[10], buf[11])
    } else if buf[0] == 0x01 && buf.len() == 10 {
        (buf[1], buf[2], buf[3], buf[4], buf[8], buf[9], buf[5], buf[6], buf[7])
    } else {
        return false;
    };

    out.lx = (lx as f32 - 127.5) / 127.5;
    out.ly = -(ly as f32 - 127.5) / 127.5;
    out.rx = (rx as f32 - 127.5) / 127.5;
    out.ry = -(ry as f32 - 127.5) / 127.5;
    out.lt = l2 as f32 / 255.0;
    out.rt = r2 as f32 / 255.0;

    let dpad = b0 & 0x0F;
    out.buttons = [false; BTN_COUNT];
    out.buttons[0] = (b1 & 0x04) != 0;
    out.buttons[1] = (b1 & 0x01) != 0;
    out.buttons[2] = (b1 & 0x08) != 0;
    out.buttons[3] = (b1 & 0x02) != 0;
    out.buttons[4] = matches!(dpad, 0 | 1 | 7);
    out.buttons[5] = matches!(dpad, 3 | 4 | 5);
    out.buttons[6] = matches!(dpad, 5 | 6 | 7);
    out.buttons[7] = matches!(dpad, 1 | 2 | 3);
    out.buttons[8] = (b1 & 0x40) != 0;
    out.buttons[9] = (b1 & 0x80) != 0;
    out.buttons[10] = (b1 & 0x10) != 0;
    out.buttons[11] = (b2 & 0x01) != 0;
    out.buttons[12] = (b1 & 0x20) != 0;
    out.buttons[13] = (b2 & 0x02) != 0;
    out.buttons[14] = (b0 & 0x20) != 0;
    out.buttons[15] = (b0 & 0x40) != 0;
    out.buttons[16] = (b0 & 0x10) != 0;
    out.buttons[17] = (b0 & 0x80) != 0;
    true
}

fn parse_switch_pro_packet(buf: &[u8], out: &mut LivePadState) -> bool {
    if buf.len() >= 12 && (buf[0] == 0x30 || buf[0] == 0x21) {
        let b3 = buf[3];
        let b4 = buf[4];
        let b5 = buf[5];

        let lx_raw = (buf[6] as u16) | (((buf[7] & 0x0F) as u16) << 8);
        let ly_raw = ((buf[7] >> 4) as u16) | ((buf[8] as u16) << 4);
        let rx_raw = (buf[9] as u16) | (((buf[10] & 0x0F) as u16) << 8);
        let ry_raw = ((buf[10] >> 4) as u16) | ((buf[11] as u16) << 4);

        out.lx = ((lx_raw as f32 - 2048.0) / 1450.0).clamp(-1.0, 1.0);
        out.ly = ((ly_raw as f32 - 2048.0) / 1450.0).clamp(-1.0, 1.0);
        out.rx = ((rx_raw as f32 - 2048.0) / 1450.0).clamp(-1.0, 1.0);
        out.ry = ((ry_raw as f32 - 2048.0) / 1450.0).clamp(-1.0, 1.0);

        out.buttons = [false; BTN_COUNT];
        out.buttons[0] = (b5 & 0x80) != 0;
        out.buttons[1] = (b5 & 0x40) != 0;
        out.buttons[2] = (b3 & 0x80) != 0;
        out.buttons[3] = (b3 & 0x40) != 0;
        out.buttons[4] = (b5 & 0x02) != 0;
        out.buttons[5] = (b5 & 0x01) != 0;
        out.buttons[6] = (b5 & 0x08) != 0;
        out.buttons[7] = (b5 & 0x04) != 0;
        out.buttons[8] = (b4 & 0x08) != 0;
        out.buttons[9] = (b4 & 0x04) != 0;
        out.buttons[10] = (b4 & 0x01) != 0;
        out.buttons[11] = (b4 & 0x10) != 0;
        out.buttons[12] = (b4 & 0x02) != 0;
        out.buttons[13] = (b4 & 0x20) != 0; // Switch Pro Capture
        out.buttons[14] = (b3 & 0x04) != 0;
        out.buttons[15] = (b3 & 0x08) != 0;
        out.buttons[16] = (b3 & 0x01) != 0;
        out.buttons[17] = (b3 & 0x02) != 0;
        out.lt = if out.buttons[0] { 1.0 } else { 0.0 };
        out.rt = if out.buttons[2] { 1.0 } else { 0.0 };
        return true;
    }
    if buf.len() >= 12 && buf[0] == 0x3F {
        let b1 = buf[1];
        let b2 = buf[2];
        let hat = buf[3];
        let lx = u16::from_le_bytes([buf[4], buf[5]]) as f32;
        let ly = u16::from_le_bytes([buf[6], buf[7]]) as f32;
        let rx = u16::from_le_bytes([buf[8], buf[9]]) as f32;
        let ry = u16::from_le_bytes([buf[10], buf[11]]) as f32;

        out.lx = ((lx - 32768.0) / 32768.0).clamp(-1.0, 1.0);
        out.ly = -((ly - 32768.0) / 32768.0).clamp(-1.0, 1.0);
        out.rx = ((rx - 32768.0) / 32768.0).clamp(-1.0, 1.0);
        out.ry = -((ry - 32768.0) / 32768.0).clamp(-1.0, 1.0);

        out.buttons = [false; BTN_COUNT];
        out.buttons[0] = (b1 & 0x40) != 0;
        out.buttons[1] = (b1 & 0x10) != 0;
        out.buttons[2] = (b1 & 0x80) != 0;
        out.buttons[3] = (b1 & 0x20) != 0;
        out.buttons[4] = matches!(hat, 0 | 1 | 7);
        out.buttons[5] = matches!(hat, 3 | 4 | 5);
        out.buttons[6] = matches!(hat, 5 | 6 | 7);
        out.buttons[7] = matches!(hat, 1 | 2 | 3);
        out.buttons[8] = (b2 & 0x04) != 0;
        out.buttons[9] = (b2 & 0x08) != 0;
        out.buttons[10] = (b2 & 0x01) != 0;
        out.buttons[11] = (b2 & 0x10) != 0;
        out.buttons[12] = (b2 & 0x02) != 0;
        out.buttons[13] = (b2 & 0x20) != 0; // Switch Pro Capture
        out.buttons[14] = (b1 & 0x01) != 0;
        out.buttons[15] = (b1 & 0x02) != 0;
        out.buttons[16] = (b1 & 0x04) != 0;
        out.buttons[17] = (b1 & 0x08) != 0;
        out.lt = if out.buttons[0] { 1.0 } else { 0.0 };
        out.rt = if out.buttons[2] { 1.0 } else { 0.0 };
        return true;
    }
    false
}

// =========================================================================
// Background Unified Input + Feedback Engine
// =========================================================================

struct ButtonRuntime {
    prev_phys: bool,
    toggled_on: bool,
    emitted_down: bool,
    active_action: ParsedAction,
    turbo_phase_on: bool,
    turbo_last_toggle: Instant,
}

impl ButtonRuntime {
    fn new() -> Self {
        Self {
            prev_phys: false,
            toggled_on: false,
            emitted_down: false,
            active_action: ParsedAction::None,
            turbo_phase_on: false,
            turbo_last_toggle: Instant::now(),
        }
    }

    fn release_if_held(&mut self, out: &os_io::VirtualOutput) {
        if self.emitted_down {
            emit_action(out, &self.active_action, false);
            self.emitted_down = false;
        }
        self.toggled_on = false;
        self.prev_phys = false;
    }
}

pub struct InputMapperEngine {
    config: Arc<Mutex<MapperConfig>>,
    live: Arc<Mutex<LivePadState>>,
    feedback: Arc<Mutex<FeedbackState>>,
    stop_flag: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl InputMapperEngine {
    pub fn start(initial_cfg: MapperConfig) -> Self {
        let config = Arc::new(Mutex::new(initial_cfg));
        let live = Arc::new(Mutex::new(LivePadState::default()));
        let feedback = Arc::new(Mutex::new(FeedbackState::default()));
        let stop_flag = Arc::new(AtomicBool::new(false));

        let cfg_t = Arc::clone(&config);
        let live_t = Arc::clone(&live);
        let fb_t = Arc::clone(&feedback);
        let stop_t = Arc::clone(&stop_flag);

        let handle = thread::spawn(move || {
            run_mapper_loop(cfg_t, live_t, fb_t, stop_t);
        });

        Self {
            config,
            live,
            feedback,
            stop_flag,
            handle: Some(handle),
        }
    }

    pub fn update_config(&self, cfg: MapperConfig) {
        if let Ok(mut guard) = self.config.lock() {
            *guard = cfg;
        }
    }

    pub fn set_feedback(&self, req: FeedbackRequest) {
        if let Ok(mut g) = self.feedback.lock() {
            g.left_rumble = req.left_rumble;
            g.right_rumble = req.right_rumble;
            g.ps_rgb = req.ps_rgb;
            g.ps_player_led = req.ps_player_led;
            g.ps_lt = req.ps_lt;
            g.ps_rt = req.ps_rt;
            g.sw_left_freq = req.sw_left_freq;
            g.sw_right_freq = req.sw_right_freq;
            g.sw_home_led = req.sw_home_led;
            g.sw_player_led = req.sw_player_led;
            g.update_leds = req.update_leds;
            g.active_rumble = req.left_rumble > 0 || req.right_rumble > 0;
            g.dirty = true;
        }
    }

    pub fn live_snapshot(&self) -> LivePadState {
        self.live.lock().map(|g| g.clone()).unwrap_or_default()
    }

    pub fn shutdown(&mut self) {
        if let Ok(mut g) = self.feedback.lock() {
            g.left_rumble = 0;
            g.right_rumble = 0;
            g.active_rumble = false;
            g.dirty = true;
        }
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

fn apply_deadzone(x: f32, y: f32, dz: f32) -> (f32, f32) {
    let mag = (x * x + y * y).sqrt();
    if mag <= dz {
        (0.0, 0.0)
    } else {
        let scaled = ((mag - dz) / (1.0 - dz).max(0.01)).clamp(0.0, 1.0);
        let s = scaled / mag;
        (x * s, y * s)
    }
}

fn run_mapper_loop(
    config_arc: Arc<Mutex<MapperConfig>>,
    live_arc: Arc<Mutex<LivePadState>>,
    fb_arc: Arc<Mutex<FeedbackState>>,
    stop_flag: Arc<AtomicBool>,
) {
    let vout = os_io::VirtualOutput::new();
    let tk_guard = os_io::TouchKeyboardGuard::activate();
    let mut last_tk_check = Instant::now();
    let mut xbox = os_io::XboxBackend::new();
    let mut hid_api = HidApi::new().ok();
    let mut hid_dev: Option<(MapperStyle, bool, hidapi::HidDevice)> = None;
    let mut last_hid_scan = Instant::now() - Duration::from_secs(5);
    let mut sw_seq: u8 = 0;
    let mut last_sw_rumble_send = Instant::now() - Duration::from_secs(1);

    let mut btn_rt: Vec<ButtonRuntime> = (0..BTN_COUNT).map(|_| ButtonRuntime::new()).collect();
    let mut lt_full_rt = ButtonRuntime::new();
    let mut rt_full_rt = ButtonRuntime::new();
    let mut wasd_held = [false; 4];
    let mut cursor_acc_x = 0.0_f32;
    let mut cursor_acc_y = 0.0_f32;
    let mut scroll_acc = 0.0_f32;
    let mut prev_lt = 0.0_f32;
    let mut prev_rt = 0.0_f32;
    let mut rescue_paused = false;
    let mut current_pad = LivePadState::default();

    let release_all = |btn_rt: &mut [ButtonRuntime],
                       lt_full: &mut ButtonRuntime,
                       rt_full: &mut ButtonRuntime,
                       wasd: &mut [bool; 4]| {
        for r in btn_rt.iter_mut() {
            r.release_if_held(&vout);
        }
        lt_full.release_if_held(&vout);
        rt_full.release_if_held(&vout);
        let keys = [CanonicalKey::W, CanonicalKey::A, CanonicalKey::S, CanonicalKey::D];
        for i in 0..4 {
            if wasd[i] {
                vout.key_event(keys[i], false);
                wasd[i] = false;
            }
        }
    };

    while !stop_flag.load(Ordering::Relaxed) {
        let cfg = config_arc.lock().map(|g| g.clone()).unwrap_or_default();
        let mut polled_ok = false;

        match cfg.style {
            MapperStyle::Xbox => {
                hid_dev = None;
                if xbox.poll(&cfg.lt_rule, &cfg.rt_rule, &mut current_pad) {
                    polled_ok = true;
                }
                let fb_cmd = fb_arc.lock().ok().and_then(|mut g| {
                    if g.dirty {
                        g.dirty = false;
                        Some(*g)
                    } else {
                        None
                    }
                });
                if let Some(fb) = fb_cmd {
                    xbox.set_rumble(fb.left_rumble, fb.right_rumble);
                }
            }
            MapperStyle::PlayStation | MapperStyle::SwitchPro => {
                let need_reopen = match &hid_dev {
                    Some((st, _, _)) => *st != cfg.style,
                    None => true,
                };
                if need_reopen && last_hid_scan.elapsed() >= Duration::from_millis(800) {
                    last_hid_scan = Instant::now();
                    hid_dev = None;
                    if let Some(api) = hid_api.as_mut() {
                        let _ = api.refresh_devices();
                        let found = api.device_list().find_map(|d| match cfg.style {
                            MapperStyle::PlayStation
                                if d.vendor_id() == VID_SONY
                                    && (d.product_id() == PID_DUALSENSE
                                        || d.product_id() == PID_DUALSENSE_EDGE)
                                    && (d.interface_number() == 3
                                        || d.interface_number() == -1
                                        || d.usage_page() == 1) =>
                            {
                                Some((d.path().to_owned(), d.interface_number() == -1))
                            }
                            MapperStyle::SwitchPro
                                if d.vendor_id() == VID_NINTENDO
                                    && d.product_id() == PID_SWITCH_PRO =>
                            {
                                Some((d.path().to_owned(), false))
                            }
                            _ => None,
                        });
                        if let Some((path, is_bt)) = found {
                            if let Ok(dev) = api.open_path(&path) {
                                let _ = dev.set_blocking_mode(false);
                                if cfg.style == MapperStyle::SwitchPro {
                                    init_switch_pro(&dev);
                                } else if cfg.style == MapperStyle::PlayStation && is_bt {
                                    // Unlock DualSense Bluetooth full report 0x31
                                    let mut feat = [0u8; 41];
                                    feat[0] = 0x05;
                                    let _ = dev.get_feature_report(&mut feat);
                                }
                                hid_dev = Some((cfg.style, is_bt, dev));
                            }
                        }
                    }
                }

                if let Some((st, is_bt, dev)) = &hid_dev {
                    // Unified feedback over the exact same active HID handle
                    let fb_cmd = fb_arc.lock().ok().and_then(|mut g| {
                        let periodic_sw = *st == MapperStyle::SwitchPro
                            && g.active_rumble
                            && last_sw_rumble_send.elapsed() >= Duration::from_millis(50);
                        if g.dirty || periodic_sw {
                            let snap = *g;
                            g.dirty = false;
                            g.update_leds = false;
                            Some(snap)
                        } else {
                            None
                        }
                    });
                    if let Some(fb) = fb_cmd {
                        match st {
                            MapperStyle::PlayStation => {
                                send_dualsense_feedback(dev, *is_bt, fb);
                            }
                            MapperStyle::SwitchPro => {
                                if fb.update_leds {
                                    let led_bits: u8 = match fb.sw_player_led {
                                        1 => 0x01,
                                        2 => 0x03,
                                        3 => 0x07,
                                        4.. => 0x0F,
                                        _ => 0x00,
                                    };
                                    send_switch_subcmd(dev, &mut sw_seq, 0x30, &[led_bits]);
                                    let inten = ((fb.sw_home_led as u16 * 15) / 100).min(15) as u8;
                                    let mini = if inten == 0 { 0x00 } else { 0x01 };
                                    send_switch_subcmd(
                                        dev,
                                        &mut sw_seq,
                                        0x38,
                                        &[(mini << 4) | 0x01, (inten << 4) | inten, 0xF0],
                                    );
                                }
                                send_switch_rumble_pkt(dev, &mut sw_seq, fb);
                                last_sw_rumble_send = Instant::now();
                            }
                            MapperStyle::Xbox => {}
                        }
                    }

                    let mut buf = [0u8; 80];
                    let mut read_err = false;
                    for _ in 0..8 {
                        match dev.read(&mut buf) {
                            Ok(0) => break,
                            Ok(n) => {
                                let ok = match st {
                                    MapperStyle::PlayStation => {
                                        let parsed =
                                            parse_dualsense_packet(&buf[..n], &mut current_pad);
                                        if parsed {
                                            current_pad.buttons[0] =
                                                current_pad.lt >= cfg.lt_rule.soft_pull;
                                            current_pad.buttons[2] =
                                                current_pad.rt >= cfg.rt_rule.soft_pull;
                                        }
                                        parsed
                                    }
                                    MapperStyle::SwitchPro => {
                                        parse_switch_pro_packet(&buf[..n], &mut current_pad)
                                    }
                                    MapperStyle::Xbox => false,
                                };
                                if ok {
                                    polled_ok = true;
                                    current_pad.connected = true;
                                    current_pad.source_name = match st {
                                        MapperStyle::PlayStation => {
                                            if *is_bt {
                                                "DualSense BT HID".to_string()
                                            } else {
                                                "DualSense USB HID".to_string()
                                            }
                                        }
                                        MapperStyle::SwitchPro => "Switch Pro HID".to_string(),
                                        MapperStyle::Xbox => "Xbox".to_string(),
                                    };
                                }
                            }
                            Err(_) => {
                                read_err = true;
                                break;
                            }
                        }
                    }
                    if read_err {
                        hid_dev = None;
                        current_pad.connected = false;
                    } else if current_pad.connected {
                        polled_ok = true;
                    }
                }
            }
        }

        if !polled_ok {
            current_pad = LivePadState::default();
        }
        current_pad.rescue_paused = rescue_paused;

        if let Ok(mut live) = live_arc.lock() {
            *live = current_pad.clone();
        }

        if !cfg.enabled || !current_pad.connected {
            release_all(&mut btn_rt, &mut lt_full_rt, &mut rt_full_rt, &mut wasd_held);
            thread::sleep(Duration::from_millis(8));
            continue;
        }

        // Check RescueToggle first so user can unpause even while rescue_paused == true
        for idx in 0..BTN_COUNT {
            let rule = cfg.rules.get(idx).cloned().unwrap_or_default();
            if parse_action(rule.category, &rule.value) == ParsedAction::RescueToggle {
                let phys = current_pad.buttons[idx];
                if phys && !btn_rt[idx].prev_phys {
                    rescue_paused = !rescue_paused;
                }
                btn_rt[idx].prev_phys = phys;
            }
        }

        if rescue_paused {
            release_all(&mut btn_rt, &mut lt_full_rt, &mut rt_full_rt, &mut wasd_held);
            thread::sleep(Duration::from_millis(8));
            continue;
        }

        let now = Instant::now();
        if last_tk_check.elapsed() >= Duration::from_millis(60) {
            last_tk_check = now;
            tk_guard.suppress_if_visible();
        }

        for idx in 0..BTN_COUNT {
            let rule = cfg.rules.get(idx).cloned().unwrap_or_default();
            let action = parse_action(rule.category, &rule.value);

            if matches!(
                action,
                ParsedAction::CursorMove
                    | ParsedAction::ScrollWheel
                    | ParsedAction::StickWasd
                    | ParsedAction::RescueToggle
            ) {
                if action != ParsedAction::RescueToggle {
                    btn_rt[idx].release_if_held(&vout);
                }
                continue;
            }

            let phys = if idx == 0 && cfg.style != MapperStyle::SwitchPro {
                if cfg.lt_rule.hair_trigger {
                    current_pad.lt > 0.08 && current_pad.lt >= prev_lt - 0.02
                } else {
                    current_pad.lt >= cfg.lt_rule.soft_pull
                }
            } else if idx == 2 && cfg.style != MapperStyle::SwitchPro {
                if cfg.rt_rule.hair_trigger {
                    current_pad.rt > 0.08 && current_pad.rt >= prev_rt - 0.02
                } else {
                    current_pad.rt >= cfg.rt_rule.soft_pull
                }
            } else {
                current_pad.buttons[idx]
            };

            let rt = &mut btn_rt[idx];

            if rt.active_action != action {
                rt.release_if_held(&vout);
                rt.active_action = action.clone();
            }

            let logical_on = if rule.toggle {
                if phys && !rt.prev_phys {
                    rt.toggled_on = !rt.toggled_on;
                }
                rt.toggled_on
            } else {
                phys
            };
            rt.prev_phys = phys;

            if logical_on {
                if rule.turbo {
                    let hz = rule.turbo_hz.clamp(1, 60) as u64;
                    let half_period = Duration::from_millis((500 / hz).max(8));
                    if now.duration_since(rt.turbo_last_toggle) >= half_period {
                        rt.turbo_last_toggle = now;
                        rt.turbo_phase_on = !rt.turbo_phase_on;
                        if rt.turbo_phase_on != rt.emitted_down {
                            emit_action(&vout, &rt.active_action, rt.turbo_phase_on);
                            rt.emitted_down = rt.turbo_phase_on;
                        }
                    }
                } else if !rt.emitted_down {
                    emit_action(&vout, &rt.active_action, true);
                    rt.emitted_down = true;
                }
            } else if rt.emitted_down {
                emit_action(&vout, &rt.active_action, false);
                rt.emitted_down = false;
                rt.turbo_phase_on = false;
            }
        }

        if cfg.style != MapperStyle::SwitchPro {
            for (val, rule, rt) in [
                (current_pad.lt, &cfg.lt_rule, &mut lt_full_rt),
                (current_pad.rt, &cfg.rt_rule, &mut rt_full_rt),
            ] {
                let full_act = parse_action(MappedCat::Keyboard, &rule.full_pull_action);
                let full_act = if full_act == ParsedAction::None {
                    parse_action(MappedCat::Mouse, &rule.full_pull_action)
                } else {
                    full_act
                };
                if rt.active_action != full_act {
                    rt.release_if_held(&vout);
                    rt.active_action = full_act;
                }
                let pressed = val >= rule.full_pull;
                if pressed && !rt.emitted_down {
                    emit_action(&vout, &rt.active_action, true);
                    rt.emitted_down = true;
                } else if !pressed && rt.emitted_down {
                    emit_action(&vout, &rt.active_action, false);
                    rt.emitted_down = false;
                }
            }
        }
        prev_lt = current_pad.lt;
        prev_rt = current_pad.rt;

        let mut any_wasd_active = false;
        let mut target_wasd = [false; 4];

        for (stick_idx, raw_x, raw_y) in [
            (8usize, current_pad.lx, current_pad.ly),
            (9usize, current_pad.rx, current_pad.ry),
        ] {
            let rule = cfg.rules.get(stick_idx).cloned().unwrap_or_default();
            let action = parse_action(rule.category, &rule.value);
            let (sx, sy) = apply_deadzone(raw_x, raw_y, cfg.deadzone);

            match action {
                ParsedAction::CursorMove => {
                    let mag = (sx * sx + sy * sy).sqrt();
                    if mag > 0.001 {
                        let speed = cfg.cursor_speed * (0.35 + 0.65 * mag);
                        vout.set_scroll_speed(cfg.scroll_speed);
                        cursor_acc_x += sx * speed;
                        cursor_acc_y += -sy * speed;
                        let dx = cursor_acc_x.trunc() as i32;
                        let dy = cursor_acc_y.trunc() as i32;
                        if dx != 0 || dy != 0 {
                            cursor_acc_x -= dx as f32;
                            cursor_acc_y -= dy as f32;
                            vout.mouse_move(dx, dy);
                        }
                    }
                }
                ParsedAction::ScrollWheel => {
                    if sy.abs() > 0.05 {
                        scroll_acc += sy * 22.0;
                        let step = scroll_acc.trunc() as i32;
                        if step.abs() >= 15 {
                            scroll_acc -= step as f32;
                            vout.mouse_wheel(step);
                        }
                    }
                }
                ParsedAction::StickWasd => {
                    any_wasd_active = true;
                    if sy > 0.30 {
                        target_wasd[0] = true;
                    }
                    if sx < -0.30 {
                        target_wasd[1] = true;
                    }
                    if sy < -0.30 {
                        target_wasd[2] = true;
                    }
                    if sx > 0.30 {
                        target_wasd[3] = true;
                    }
                }
                _ => {}
            }
        }

        let wasd_keys = [CanonicalKey::W, CanonicalKey::A, CanonicalKey::S, CanonicalKey::D];
        for i in 0..4 {
            let want = any_wasd_active && target_wasd[i];
            if want != wasd_held[i] {
                vout.key_event(wasd_keys[i], want);
                wasd_held[i] = want;
            }
        }

        thread::sleep(Duration::from_millis(4));
    }

    xbox.set_rumble(0, 0);
    if let Some((st, is_bt, dev)) = &hid_dev {
        match st {
            MapperStyle::SwitchPro => {
                send_switch_rumble_pkt(dev, &mut sw_seq, FeedbackState::default());
            }
            MapperStyle::PlayStation => {
                send_dualsense_feedback(dev, *is_bt, FeedbackState::default());
            }
            MapperStyle::Xbox => {}
        }
    }
    release_all(&mut btn_rt, &mut lt_full_rt, &mut rt_full_rt, &mut wasd_held);
}

static GLOBAL_SCROLL_SPEED_BITS: std::sync::atomic::AtomicU32 =
    std::sync::atomic::AtomicU32::new(1.0_f32.to_bits());

pub fn set_scroll_speed(speed: f32) {
    GLOBAL_SCROLL_SPEED_BITS.store(
        speed.clamp(0.1, 10.0).to_bits(),
        std::sync::atomic::Ordering::Relaxed,
    );
}

pub(crate) fn scale_wheel_delta(raw: i32) -> u32 {
    let scale = f32::from_bits(
        GLOBAL_SCROLL_SPEED_BITS.load(std::sync::atomic::Ordering::Relaxed),
    )
    .clamp(0.1, 10.0);
    ((raw as f32 * scale).round() as i32) as u32
}


