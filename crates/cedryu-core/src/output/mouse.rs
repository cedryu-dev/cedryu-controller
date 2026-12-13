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

#[derive(Debug, Clone, Copy, Default)]
pub struct MouseButtons {
    pub left: bool,
    pub right: bool,
    pub middle: bool,
}

pub trait MouseOutput: Send {
    fn apply(&mut self, dx: i32, dy: i32, buttons: MouseButtons, wheel: i32) -> Result<(), OutputError>;
    fn release_all(&mut self);
}

pub fn create_mouse_output() -> Box<dyn MouseOutput> {
    #[cfg(windows)]
    {
        Box::new(windows_mouse::WindowsMouseOutput::default())
    }
    #[cfg(target_os = "linux")]
    {
        Box::new(linux_mouse::LinuxMouseOutput::new())
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        Box::new(NoopMouseOutput)
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
struct NoopMouseOutput;

#[cfg(not(any(windows, target_os = "linux")))]
impl MouseOutput for NoopMouseOutput {
    fn apply(&mut self, _dx: i32, _dy: i32, _buttons: MouseButtons, _wheel: i32) -> Result<(), OutputError> {
        Ok(())
    }
    fn release_all(&mut self) {}
}

#[cfg(windows)]
mod windows_mouse {
    use super::{MouseButtons, MouseOutput, OutputError};
    use std::mem::{size_of, zeroed};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP,
        MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN,
        MOUSEEVENTF_RIGHTUP, MOUSEEVENTF_WHEEL, MOUSEINPUT,
    };

    #[derive(Default)]
    pub struct WindowsMouseOutput {
        held: MouseButtons,
    }

    impl WindowsMouseOutput {
        fn push_mouse_event(events: &mut Vec<INPUT>, dx: i32, dy: i32, flags: u32, mouse_data: u32) {
            let mut input: INPUT = unsafe { zeroed() };
            input.r#type = INPUT_MOUSE;
            input.Anonymous = INPUT_0 {
                mi: MOUSEINPUT {
                    dx,
                    dy,
                    mouseData: mouse_data,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            };
            events.push(input);
        }

        fn send_events(events: &[INPUT]) -> Result<(), OutputError> {
            if events.is_empty() {
                return Ok(());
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

    impl MouseOutput for WindowsMouseOutput {
        fn apply(
            &mut self,
            dx: i32,
            dy: i32,
            buttons: MouseButtons,
            wheel: i32,
        ) -> Result<(), OutputError> {
            let mut events = Vec::with_capacity(5);

            if dx != 0 || dy != 0 {
                Self::push_mouse_event(&mut events, dx, dy, MOUSEEVENTF_MOVE, 0);
            }
            if wheel != 0 {
                Self::push_mouse_event(&mut events, 0, 0, MOUSEEVENTF_WHEEL, wheel as u32);
            }
            if buttons.left != self.held.left {
                let flag = if buttons.left {
                    MOUSEEVENTF_LEFTDOWN
                } else {
                    MOUSEEVENTF_LEFTUP
                };
                Self::push_mouse_event(&mut events, 0, 0, flag, 0);
                self.held.left = buttons.left;
            }
            if buttons.right != self.held.right {
                let flag = if buttons.right {
                    MOUSEEVENTF_RIGHTDOWN
                } else {
                    MOUSEEVENTF_RIGHTUP
                };
                Self::push_mouse_event(&mut events, 0, 0, flag, 0);
                self.held.right = buttons.right;
            }
            if buttons.middle != self.held.middle {
                let flag = if buttons.middle {
                    MOUSEEVENTF_MIDDLEDOWN
                } else {
                    MOUSEEVENTF_MIDDLEUP
                };
                Self::push_mouse_event(&mut events, 0, 0, flag, 0);
                self.held.middle = buttons.middle;
            }

            Self::send_events(&events)
        }

        fn release_all(&mut self) {
            let _ = self.apply(0, 0, MouseButtons::default(), 0);
        }
    }

    impl Drop for WindowsMouseOutput {
        fn drop(&mut self) {
            self.release_all();
        }
    }
}

#[cfg(target_os = "linux")]
mod linux_mouse {
    use super::{MouseButtons, MouseOutput, OutputError};
    use std::fs::{File, OpenOptions};
    use std::io::Write;
    use std::mem::{size_of, zeroed};
    use std::os::unix::io::AsRawFd;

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

    const UI_SET_EVBIT: libc::c_ulong = 0x4004_5564;
    const UI_SET_KEYBIT: libc::c_ulong = 0x4004_5565;
    const UI_SET_RELBIT: libc::c_ulong = 0x4004_5566;
    const UI_DEV_SETUP: libc::c_ulong = 0x405C_5503;
    const UI_DEV_CREATE: libc::c_ulong = 0x5501;
    const UI_DEV_DESTROY: libc::c_ulong = 0x5502;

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

    pub struct LinuxMouseOutput {
        file: Option<File>,
        held: MouseButtons,
    }

    impl LinuxMouseOutput {
        pub fn new() -> Self {
            let file = Self::open_uinput().ok();
            if file.is_none() {
                tracing::warn!("failed to initialize /dev/uinput mouse; mouse output degraded to no-op");
            }
            Self {
                file,
                held: MouseButtons::default(),
            }
        }

        fn open_uinput() -> std::io::Result<File> {
            let file = OpenOptions::new().write(true).open("/dev/uinput")?;
            let fd = file.as_raw_fd();
            unsafe {
                libc::ioctl(fd, UI_SET_EVBIT as _, EV_KEY as libc::c_int);
                libc::ioctl(fd, UI_SET_KEYBIT as _, BTN_LEFT as libc::c_int);
                libc::ioctl(fd, UI_SET_KEYBIT as _, BTN_RIGHT as libc::c_int);
                libc::ioctl(fd, UI_SET_KEYBIT as _, BTN_MIDDLE as libc::c_int);

                libc::ioctl(fd, UI_SET_EVBIT as _, EV_REL as libc::c_int);
                libc::ioctl(fd, UI_SET_RELBIT as _, REL_X as libc::c_int);
                libc::ioctl(fd, UI_SET_RELBIT as _, REL_Y as libc::c_int);
                libc::ioctl(fd, UI_SET_RELBIT as _, REL_WHEEL as libc::c_int);

                let mut setup: UinputSetup = zeroed();
                setup.id = InputId {
                    bustype: 0x06,
                    vendor: 0x1D6B,
                    product: 0x0001,
                    version: 1,
                };
                let label = b"Cedryu Virtual Mouse";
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
                std::slice::from_raw_parts((&ev as *const InputEvent) as *const u8, size_of::<InputEvent>())
            };
            file.write_all(bytes)
        }
    }

    impl MouseOutput for LinuxMouseOutput {
        fn apply(
            &mut self,
            dx: i32,
            dy: i32,
            buttons: MouseButtons,
            wheel: i32,
        ) -> Result<(), OutputError> {
            if self.file.is_none() {
                return Ok(());
            }
            let mut dirty = false;
            if dx != 0 {
                self.emit(EV_REL, REL_X, dx)?;
                dirty = true;
            }
            if dy != 0 {
                self.emit(EV_REL, REL_Y, dy)?;
                dirty = true;
            }
            if wheel != 0 {
                self.emit(EV_REL, REL_WHEEL, wheel)?;
                dirty = true;
            }
            if buttons.left != self.held.left {
                self.emit(EV_KEY, BTN_LEFT, i32::from(buttons.left))?;
                self.held.left = buttons.left;
                dirty = true;
            }
            if buttons.right != self.held.right {
                self.emit(EV_KEY, BTN_RIGHT, i32::from(buttons.right))?;
                self.held.right = buttons.right;
                dirty = true;
            }
            if buttons.middle != self.held.middle {
                self.emit(EV_KEY, BTN_MIDDLE, i32::from(buttons.middle))?;
                self.held.middle = buttons.middle;
                dirty = true;
            }
            if dirty {
                self.emit(EV_SYN, SYN_REPORT, 0)?;
            }
            Ok(())
        }

        fn release_all(&mut self) {
            let _ = self.apply(0, 0, MouseButtons::default(), 0);
        }
    }

    impl Drop for LinuxMouseOutput {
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
