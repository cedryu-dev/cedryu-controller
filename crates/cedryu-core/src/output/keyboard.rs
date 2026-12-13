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
use super::OutputError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RescueKeyChord {
    AltTab,
    AltShiftTab,
    TaskManager,
    VolumeUp,
    VolumeDown,
    VolumeMute,
    PowerMenu,
    OskTrigger,
}

pub trait KeyboardOutput: Send {
    fn send_rescue_chord(&mut self, chord: RescueKeyChord) -> Result<(), OutputError>;
    fn release_all(&mut self);
}

pub fn create_keyboard_output() -> Box<dyn KeyboardOutput> {
    #[cfg(windows)]
    {
        Box::new(windows_kbd::WindowsKeyboardOutput)
    }
    #[cfg(target_os = "linux")]
    {
        Box::new(linux_kbd::LinuxKeyboardOutput::new())
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        Box::new(NoopKeyboardOutput)
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
struct NoopKeyboardOutput;

#[cfg(not(any(windows, target_os = "linux")))]
impl KeyboardOutput for NoopKeyboardOutput {
    fn send_rescue_chord(&mut self, _chord: RescueKeyChord) -> Result<(), OutputError> {
        Ok(())
    }
    fn release_all(&mut self) {}
}

#[cfg(windows)]
mod windows_kbd {
    use super::{KeyboardOutput, OutputError, RescueKeyChord};
    use std::mem::{size_of, zeroed};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, VK_CONTROL,
        VK_ESCAPE, VK_LWIN, VK_MENU, VK_O, VK_SHIFT, VK_TAB, VK_VOLUME_DOWN, VK_VOLUME_MUTE,
        VK_VOLUME_UP, VK_X,
    };

    pub struct WindowsKeyboardOutput;

    impl WindowsKeyboardOutput {
        fn push_key(events: &mut Vec<INPUT>, vk: u16, up: bool) {
            let mut input: INPUT = unsafe { zeroed() };
            input.r#type = INPUT_KEYBOARD;
            input.Anonymous = INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                    time: 0,
                    dwExtraInfo: 0,
                },
            };
            events.push(input);
        }

        fn tap_chord(vks: &[u16]) -> Result<(), OutputError> {
            let mut events = Vec::with_capacity(vks.len() * 2);
            for &vk in vks {
                Self::push_key(&mut events, vk, false);
            }
            for &vk in vks.iter().rev() {
                Self::push_key(&mut events, vk, true);
            }
            let sent = unsafe {
                SendInput(
                    events.len() as u32,
                    events.as_ptr(),
                    size_of::<INPUT>() as i32,
                )
            };
            if sent == 0 {
                return Err(OutputError::Io(std::io::Error::last_os_error()));
            }
            Ok(())
        }
    }

    impl KeyboardOutput for WindowsKeyboardOutput {
        fn send_rescue_chord(&mut self, chord: RescueKeyChord) -> Result<(), OutputError> {
            match chord {
                RescueKeyChord::AltTab => Self::tap_chord(&[VK_MENU, VK_TAB]),
                RescueKeyChord::AltShiftTab => Self::tap_chord(&[VK_MENU, VK_SHIFT, VK_TAB]),
                RescueKeyChord::TaskManager => Self::tap_chord(&[VK_CONTROL, VK_SHIFT, VK_ESCAPE]),
                RescueKeyChord::VolumeUp => Self::tap_chord(&[VK_VOLUME_UP]),
                RescueKeyChord::VolumeDown => Self::tap_chord(&[VK_VOLUME_DOWN]),
                RescueKeyChord::VolumeMute => Self::tap_chord(&[VK_VOLUME_MUTE]),
                RescueKeyChord::PowerMenu => Self::tap_chord(&[VK_LWIN, VK_X]),
                RescueKeyChord::OskTrigger => Self::tap_chord(&[VK_CONTROL, VK_LWIN, VK_O]),
            }
        }

        fn release_all(&mut self) {
            let mut events = Vec::with_capacity(4);
            for vk in [VK_MENU, VK_CONTROL, VK_SHIFT, VK_LWIN] {
                Self::push_key(&mut events, vk, true);
            }
            unsafe {
                SendInput(
                    events.len() as u32,
                    events.as_ptr(),
                    size_of::<INPUT>() as i32,
                );
            }
        }
    }
}

#[cfg(target_os = "linux")]
mod linux_kbd {
    use super::{KeyboardOutput, OutputError, RescueKeyChord};
    use std::fs::{File, OpenOptions};
    use std::io::Write;
    use std::mem::{size_of, zeroed};
    use std::os::unix::io::AsRawFd;

    const EV_SYN: u16 = 0x00;
    const EV_KEY: u16 = 0x01;
    const SYN_REPORT: u16 = 0x00;

    const UI_SET_EVBIT: libc::c_ulong = 0x4004_5564;
    const UI_SET_KEYBIT: libc::c_ulong = 0x4004_5565;
    const UI_DEV_SETUP: libc::c_ulong = 0x405C_5503;
    const UI_DEV_CREATE: libc::c_ulong = 0x5501;
    const UI_DEV_DESTROY: libc::c_ulong = 0x5502;

    const KEY_ESC: u16 = 1;
    const KEY_TAB: u16 = 15;
    const KEY_O: u16 = 24;
    const KEY_LEFTCTRL: u16 = 29;
    const KEY_LEFTSHIFT: u16 = 42;
    const KEY_X: u16 = 45;
    const KEY_LEFTALT: u16 = 56;
    const KEY_MUTE: u16 = 113;
    const KEY_VOLUMEDOWN: u16 = 114;
    const KEY_VOLUMEUP: u16 = 115;
    const KEY_LEFTMETA: u16 = 125;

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
        time: libc::timeval,
        r#type: u16,
        code: u16,
        value: i32,
    }

    pub struct LinuxKeyboardOutput {
        file: Option<File>,
    }

    impl LinuxKeyboardOutput {
        pub fn new() -> Self {
            let file = Self::open_uinput().ok();
            Self { file }
        }

        fn open_uinput() -> std::io::Result<File> {
            let file = OpenOptions::new().write(true).open("/dev/uinput")?;
            let fd = file.as_raw_fd();
            unsafe {
                libc::ioctl(fd, UI_SET_EVBIT as _, EV_KEY as libc::c_int);
                for key in [
                    KEY_ESC,
                    KEY_TAB,
                    KEY_O,
                    KEY_LEFTCTRL,
                    KEY_LEFTSHIFT,
                    KEY_X,
                    KEY_LEFTALT,
                    KEY_MUTE,
                    KEY_VOLUMEDOWN,
                    KEY_VOLUMEUP,
                    KEY_LEFTMETA,
                ] {
                    libc::ioctl(fd, UI_SET_KEYBIT as _, key as libc::c_int);
                }

                let mut setup: UinputSetup = zeroed();
                setup.id = InputId {
                    bustype: 0x06,
                    vendor: 0x1D6B,
                    product: 0x0002,
                    version: 1,
                };
                let label = b"Cedryu Virtual Keyboard";
                setup.name[..label.len()].copy_from_slice(label);
                if libc::ioctl(fd, UI_DEV_SETUP as _, &setup) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if libc::ioctl(fd, UI_DEV_CREATE as _) < 0 {
                    return Err(std::io::Error::last_os_error());
                }
            }
            Ok(file)
        }

        fn emit(&mut self, ev_type: u16, code: u16, value: i32) -> std::io::Result<()> {
            let Some(file) = self.file.as_mut() else {
                return Ok(());
            };
            let ev = InputEvent {
                time: libc::timeval {
                    tv_sec: 0,
                    tv_usec: 0,
                },
                r#type: ev_type,
                code,
                value,
            };
            let bytes = unsafe {
                std::slice::from_raw_parts(
                    (&ev as *const InputEvent) as *const u8,
                    size_of::<InputEvent>(),
                )
            };
            file.write_all(bytes)
        }

        fn tap_chord(&mut self, keys: &[u16]) -> Result<(), OutputError> {
            for &k in keys {
                self.emit(EV_KEY, k, 1)?;
            }
            for &k in keys.iter().rev() {
                self.emit(EV_KEY, k, 0)?;
            }
            self.emit(EV_SYN, SYN_REPORT, 0)?;
            Ok(())
        }
    }

    impl KeyboardOutput for LinuxKeyboardOutput {
        fn send_rescue_chord(&mut self, chord: RescueKeyChord) -> Result<(), OutputError> {
            match chord {
                RescueKeyChord::AltTab => self.tap_chord(&[KEY_LEFTALT, KEY_TAB]),
                RescueKeyChord::AltShiftTab => {
                    self.tap_chord(&[KEY_LEFTALT, KEY_LEFTSHIFT, KEY_TAB])
                }
                RescueKeyChord::TaskManager => {
                    self.tap_chord(&[KEY_LEFTCTRL, KEY_LEFTSHIFT, KEY_ESC])
                }
                RescueKeyChord::VolumeUp => self.tap_chord(&[KEY_VOLUMEUP]),
                RescueKeyChord::VolumeDown => self.tap_chord(&[KEY_VOLUMEDOWN]),
                RescueKeyChord::VolumeMute => self.tap_chord(&[KEY_MUTE]),
                RescueKeyChord::PowerMenu => self.tap_chord(&[KEY_LEFTMETA, KEY_X]),
                RescueKeyChord::OskTrigger => self.tap_chord(&[KEY_LEFTCTRL, KEY_LEFTMETA, KEY_O]),
            }
        }

        fn release_all(&mut self) {
            for k in [KEY_LEFTALT, KEY_LEFTCTRL, KEY_LEFTSHIFT, KEY_LEFTMETA] {
                let _ = self.emit(EV_KEY, k, 0);
            }
            let _ = self.emit(EV_SYN, SYN_REPORT, 0);
        }
    }

    impl Drop for LinuxKeyboardOutput {
        fn drop(&mut self) {
            self.release_all();
            if let Some(file) = self.file.take() {
                unsafe {
                    libc::ioctl(file.as_raw_fd(), UI_DEV_DESTROY as _);
                }
            }
        }
    }
}
