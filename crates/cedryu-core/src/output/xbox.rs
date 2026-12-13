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
use cedryu_common::{Button, CanonicalInputState, VirtualOutputStatus};

pub trait VirtualXboxOutput: Send {
    fn status(&self) -> VirtualOutputStatus;
    fn submit(&mut self, state: &CanonicalInputState) -> Result<(), OutputError>;
    fn release_all(&mut self);
}

pub fn create_virtual_xbox_output(enabled: bool) -> Box<dyn VirtualXboxOutput> {
    if !enabled {
        return Box::new(FallbackVirtualXbox::new(VirtualOutputStatus::Disabled));
    }

    #[cfg(windows)]
    {
        match windows_vigem::WindowsVigemXbox::try_connect() {
            Ok(dev) => Box::new(dev),
            Err(reason) => {
                tracing::warn!(%reason, "virtual Xbox driver unavailable; degrading safely");
                Box::new(FallbackVirtualXbox::new(
                    VirtualOutputStatus::FallbackDisabled { reason },
                ))
            }
        }
    }

    #[cfg(target_os = "linux")]
    {
        match linux_xbox::LinuxUinputXbox::try_create() {
            Ok(dev) => Box::new(dev),
            Err(reason) => {
                tracing::warn!(%reason, "uinput virtual Xbox unavailable; degrading safely");
                Box::new(FallbackVirtualXbox::new(
                    VirtualOutputStatus::FallbackDisabled { reason },
                ))
            }
        }
    }

    #[cfg(not(any(windows, target_os = "linux")))]
    {
        Box::new(FallbackVirtualXbox::new(
            VirtualOutputStatus::FallbackDisabled {
                reason: "unsupported OS for virtual Xbox".to_string(),
            },
        ))
    }
}

struct FallbackVirtualXbox {
    status: VirtualOutputStatus,
}

impl FallbackVirtualXbox {
    fn new(status: VirtualOutputStatus) -> Self {
        Self { status }
    }
}

impl VirtualXboxOutput for FallbackVirtualXbox {
    fn status(&self) -> VirtualOutputStatus {
        self.status.clone()
    }

    fn submit(&mut self, _state: &CanonicalInputState) -> Result<(), OutputError> {
        Ok(())
    }

    fn release_all(&mut self) {}
}

#[derive(Debug, Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct XusbReport {
    pub buttons: u16,
    pub left_trigger: u8,
    pub right_trigger: u8,
    pub thumb_lx: i16,
    pub thumb_ly: i16,
    pub thumb_rx: i16,
    pub thumb_ry: i16,
}

impl XusbReport {
    pub fn from_canonical(state: &CanonicalInputState) -> Self {
        let mut buttons = 0u16;
        let b = state.buttons;
        if b.contains(Button::DpadUp) {
            buttons |= 0x0001;
        }
        if b.contains(Button::DpadDown) {
            buttons |= 0x0002;
        }
        if b.contains(Button::DpadLeft) {
            buttons |= 0x0004;
        }
        if b.contains(Button::DpadRight) {
            buttons |= 0x0008;
        }
        if b.contains(Button::Start) {
            buttons |= 0x0010;
        }
        if b.contains(Button::Select) {
            buttons |= 0x0020;
        }
        if b.contains(Button::L3) {
            buttons |= 0x0040;
        }
        if b.contains(Button::R3) {
            buttons |= 0x0080;
        }
        if b.contains(Button::L1) {
            buttons |= 0x0100;
        }
        if b.contains(Button::R1) {
            buttons |= 0x0200;
        }
        if b.contains(Button::Home) {
            buttons |= 0x0400;
        }
        if b.contains(Button::South) {
            buttons |= 0x1000;
        }
        if b.contains(Button::East) {
            buttons |= 0x2000;
        }
        if b.contains(Button::West) {
            buttons |= 0x4000;
        }
        if b.contains(Button::North) {
            buttons |= 0x8000;
        }

        let axis = |v: f32| -> i16 { (v.clamp(-1.0, 1.0) * 32767.0) as i16 };
        let trigger = |v: f32| -> u8 { (v.clamp(0.0, 1.0) * 255.0) as u8 };

        Self {
            buttons,
            left_trigger: trigger(state.left_trigger),
            right_trigger: trigger(state.right_trigger),
            thumb_lx: axis(state.left_stick.x),
            thumb_ly: axis(state.left_stick.y),
            thumb_rx: axis(state.right_stick.x),
            thumb_ry: axis(state.right_stick.y),
        }
    }
}

#[cfg(windows)]
mod windows_vigem {
    use super::{OutputError, VirtualXboxOutput, XusbReport};
    use cedryu_common::{CanonicalInputState, VirtualOutputStatus};
    use std::mem::{size_of, zeroed};
    use std::ptr::{null, null_mut};
    use windows_sys::core::GUID;
    use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
        SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
        SetupDiGetDeviceInterfaceDetailW, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT,
        SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
    };
    use windows_sys::Win32::Foundation::{
        CloseHandle, GetLastError, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE,
    };
    use windows_sys::Win32::Storage::FileSystem::{
        CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows_sys::Win32::System::IO::DeviceIoControl;

    const VIGEM_BUS_GUID: GUID = GUID {
        data1: 0x96E4_2B22,
        data2: 0xF5E9,
        data3: 0x42F8,
        data4: [0xB0, 0x43, 0xED, 0x0F, 0x93, 0x2F, 0x01, 0x4F],
    };

    const IOCTL_VIGEM_PLUGIN_TARGET: u32 = 0x002A_E004;
    const IOCTL_VIGEM_UNPLUG_TARGET: u32 = 0x002A_E008;
    const IOCTL_VIGEM_CHECK_VERSION: u32 = 0x002A_E00C;
    const IOCTL_VIGEM_XUSB_SUBMIT_REPORT: u32 = 0x002A_E010;
    const VIGEM_COMMON_VERSION: u32 = 0x0001;
    const TARGET_XBOX360_WIRED: u32 = 0;

    #[repr(C)]
    struct VigemCheckVersion {
        size: u32,
        version: u32,
    }

    #[repr(C)]
    struct VigemPluginTarget {
        size: u32,
        serial_no: u32,
        target_type: u32,
        vendor_id: u16,
        product_id: u16,
    }

    #[repr(C)]
    struct VigemUnplugTarget {
        size: u32,
        serial_no: u32,
    }

    #[repr(C)]
    struct VigemXusbSubmitReport {
        size: u32,
        serial_no: u32,
        report: XusbReport,
    }

    pub struct WindowsVigemXbox {
        handle: HANDLE,
        serial_no: u32,
        plugged: bool,
    }

    unsafe impl Send for WindowsVigemXbox {}

    impl WindowsVigemXbox {
        pub fn try_connect() -> Result<Self, String> {
            let handle = open_vigem_bus()?;
            let mut dev = Self {
                handle,
                serial_no: 1,
                plugged: false,
            };

            let check = VigemCheckVersion {
                size: size_of::<VigemCheckVersion>() as u32,
                version: VIGEM_COMMON_VERSION,
            };
            dev.ioctl(IOCTL_VIGEM_CHECK_VERSION, &check)
                .map_err(|e| format!("ViGEmBus version check failed: {e}"))?;

            let plugin = VigemPluginTarget {
                size: size_of::<VigemPluginTarget>() as u32,
                serial_no: dev.serial_no,
                target_type: TARGET_XBOX360_WIRED,
                vendor_id: 0x045E,
                product_id: 0x028E,
            };
            dev.ioctl(IOCTL_VIGEM_PLUGIN_TARGET, &plugin)
                .map_err(|e| format!("ViGEmBus target plugin failed: {e}"))?;

            dev.plugged = true;
            Ok(dev)
        }

        fn ioctl<T>(&self, code: u32, payload: &T) -> std::io::Result<()> {
            let mut returned = 0u32;
            let ok = unsafe {
                DeviceIoControl(
                    self.handle,
                    code,
                    (payload as *const T) as *const _,
                    size_of::<T>() as u32,
                    null_mut(),
                    0,
                    &mut returned,
                    null_mut(),
                )
            };
            if ok == 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        }

        fn submit_raw(&self, report: XusbReport) -> Result<(), OutputError> {
            let req = VigemXusbSubmitReport {
                size: size_of::<VigemXusbSubmitReport>() as u32,
                serial_no: self.serial_no,
                report,
            };
            self.ioctl(IOCTL_VIGEM_XUSB_SUBMIT_REPORT, &req)?;
            Ok(())
        }
    }

    impl VirtualXboxOutput for WindowsVigemXbox {
        fn status(&self) -> VirtualOutputStatus {
            VirtualOutputStatus::Active
        }

        fn submit(&mut self, state: &CanonicalInputState) -> Result<(), OutputError> {
            self.submit_raw(XusbReport::from_canonical(state))
        }

        fn release_all(&mut self) {
            if self.plugged {
                let _ = self.submit_raw(XusbReport::default());
            }
        }
    }

    impl Drop for WindowsVigemXbox {
        fn drop(&mut self) {
            self.release_all();
            if self.plugged {
                let unplug = VigemUnplugTarget {
                    size: size_of::<VigemUnplugTarget>() as u32,
                    serial_no: self.serial_no,
                };
                let _ = self.ioctl(IOCTL_VIGEM_UNPLUG_TARGET, &unplug);
                self.plugged = false;
            }
            if self.handle != INVALID_HANDLE_VALUE && !self.handle.is_null() {
                unsafe {
                    CloseHandle(self.handle);
                }
            }
        }
    }

    fn open_vigem_bus() -> Result<HANDLE, String> {
        let dev_info = unsafe {
            SetupDiGetClassDevsW(
                &VIGEM_BUS_GUID,
                null(),
                null_mut(),
                DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
            )
        };
        if dev_info == INVALID_HANDLE_VALUE as isize {
            return Err("ViGEmBus driver not installed".to_string());
        }

        let mut iface_data: SP_DEVICE_INTERFACE_DATA = unsafe { zeroed() };
        iface_data.cbSize = size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
        let found = unsafe {
            SetupDiEnumDeviceInterfaces(dev_info, null(), &VIGEM_BUS_GUID, 0, &mut iface_data)
        };
        if found == 0 {
            unsafe { SetupDiDestroyDeviceInfoList(dev_info) };
            return Err("ViGEmBus driver not detected".to_string());
        }

        let mut required_size = 0u32;
        unsafe {
            SetupDiGetDeviceInterfaceDetailW(
                dev_info,
                &iface_data,
                null_mut(),
                0,
                &mut required_size,
                null_mut(),
            );
        }
        if required_size == 0 {
            unsafe { SetupDiDestroyDeviceInfoList(dev_info) };
            return Err("failed to query ViGEmBus device path".to_string());
        }

        let mut detail_buf = vec![0u8; required_size as usize];
        let detail_ptr = detail_buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
        unsafe {
            (*detail_ptr).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
        }
        let ok = unsafe {
            SetupDiGetDeviceInterfaceDetailW(
                dev_info,
                &iface_data,
                detail_ptr,
                required_size,
                null_mut(),
                null_mut(),
            )
        };
        if ok == 0 {
            unsafe { SetupDiDestroyDeviceInfoList(dev_info) };
            return Err("failed to read ViGEmBus device path".to_string());
        }

        let handle = unsafe {
            CreateFileW(
                (*detail_ptr).DevicePath.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                null(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL,
                null_mut(),
            )
        };
        unsafe { SetupDiDestroyDeviceInfoList(dev_info) };

        if handle == INVALID_HANDLE_VALUE {
            let err = unsafe { GetLastError() };
            return Err(format!("failed to open ViGEmBus device (win32 error {err})"));
        }
        Ok(handle)
    }
}

#[cfg(target_os = "linux")]
mod linux_xbox {
    use super::{OutputError, VirtualXboxOutput, XusbReport};
    use cedryu_common::{CanonicalInputState, VirtualOutputStatus};
    use std::fs::{File, OpenOptions};
    use std::io::Write;
    use std::mem::{size_of, zeroed};
    use std::os::unix::io::AsRawFd;

    const EV_SYN: u16 = 0x00;
    const EV_KEY: u16 = 0x01;
    const EV_ABS: u16 = 0x03;
    const SYN_REPORT: u16 = 0x00;

    const UI_SET_EVBIT: libc::c_ulong = 0x4004_5564;
    const UI_SET_KEYBIT: libc::c_ulong = 0x4004_5565;
    const UI_SET_ABSBIT: libc::c_ulong = 0x4004_5567;
    const UI_DEV_SETUP: libc::c_ulong = 0x405C_5503;
    const UI_ABS_SETUP: libc::c_ulong = 0x401C_5504;
    const UI_DEV_CREATE: libc::c_ulong = 0x5501;
    const UI_DEV_DESTROY: libc::c_ulong = 0x5502;

    const ABS_X: u16 = 0x00;
    const ABS_Y: u16 = 0x01;
    const ABS_Z: u16 = 0x02;
    const ABS_RX: u16 = 0x03;
    const ABS_RY: u16 = 0x04;
    const ABS_RZ: u16 = 0x05;

    const BTN_SOUTH: u16 = 0x130;
    const BTN_EAST: u16 = 0x131;
    const BTN_NORTH: u16 = 0x133;
    const BTN_WEST: u16 = 0x134;
    const BTN_TL: u16 = 0x136;
    const BTN_TR: u16 = 0x137;
    const BTN_SELECT: u16 = 0x13A;
    const BTN_START: u16 = 0x13B;
    const BTN_MODE: u16 = 0x13C;
    const BTN_THUMBL: u16 = 0x13D;
    const BTN_THUMBR: u16 = 0x13E;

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
    struct InputAbsinfo {
        value: i32,
        minimum: i32,
        maximum: i32,
        fuzz: i32,
        flat: i32,
        resolution: i32,
    }

    #[repr(C)]
    struct UinputAbsSetup {
        code: u16,
        absinfo: InputAbsinfo,
    }

    #[repr(C)]
    struct InputEvent {
        time: libc::timeval,
        r#type: u16,
        code: u16,
        value: i32,
    }

    pub struct LinuxUinputXbox {
        file: File,
    }

    impl LinuxUinputXbox {
        pub fn try_create() -> Result<Self, String> {
            let file = OpenOptions::new()
                .write(true)
                .open("/dev/uinput")
                .map_err(|e| format!("cannot open /dev/uinput: {e}"))?;
            let fd = file.as_raw_fd();
            unsafe {
                libc::ioctl(fd, UI_SET_EVBIT as _, EV_KEY as libc::c_int);
                for btn in [
                    BTN_SOUTH, BTN_EAST, BTN_NORTH, BTN_WEST, BTN_TL, BTN_TR, BTN_SELECT,
                    BTN_START, BTN_MODE, BTN_THUMBL, BTN_THUMBR,
                ] {
                    libc::ioctl(fd, UI_SET_KEYBIT as _, btn as libc::c_int);
                }

                libc::ioctl(fd, UI_SET_EVBIT as _, EV_ABS as libc::c_int);
                for axis in [ABS_X, ABS_Y, ABS_RX, ABS_RY] {
                    libc::ioctl(fd, UI_SET_ABSBIT as _, axis as libc::c_int);
                    let setup = UinputAbsSetup {
                        code: axis,
                        absinfo: InputAbsinfo {
                            value: 0,
                            minimum: -32768,
                            maximum: 32767,
                            fuzz: 16,
                            flat: 128,
                            resolution: 0,
                        },
                    };
                    libc::ioctl(fd, UI_ABS_SETUP as _, &setup);
                }
                for trigger in [ABS_Z, ABS_RZ] {
                    libc::ioctl(fd, UI_SET_ABSBIT as _, trigger as libc::c_int);
                    let setup = UinputAbsSetup {
                        code: trigger,
                        absinfo: InputAbsinfo {
                            value: 0,
                            minimum: 0,
                            maximum: 255,
                            fuzz: 0,
                            flat: 0,
                            resolution: 0,
                        },
                    };
                    libc::ioctl(fd, UI_ABS_SETUP as _, &setup);
                }

                let mut setup: UinputSetup = zeroed();
                setup.id = InputId {
                    bustype: 0x03,
                    vendor: 0x045E,
                    product: 0x028E,
                    version: 0x0110,
                };
                let label = b"Microsoft X-Box 360 pad";
                setup.name[..label.len()].copy_from_slice(label);
                if libc::ioctl(fd, UI_DEV_SETUP as _, &setup) < 0 {
                    return Err(format!("UI_DEV_SETUP failed: {}", std::io::Error::last_os_error()));
                }
                if libc::ioctl(fd, UI_DEV_CREATE as _) < 0 {
                    return Err(format!("UI_DEV_CREATE failed: {}", std::io::Error::last_os_error()));
                }
            }
            Ok(Self { file })
        }

        fn emit(&mut self, ev_type: u16, code: u16, value: i32) -> std::io::Result<()> {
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
            self.file.write_all(bytes)
        }

        fn submit_raw(&mut self, r: XusbReport) -> Result<(), OutputError> {
            self.emit(EV_ABS, ABS_X, i32::from(r.thumb_lx))?;
            self.emit(EV_ABS, ABS_Y, i32::from(-r.thumb_ly.saturating_neg()))?;
            self.emit(EV_ABS, ABS_RX, i32::from(r.thumb_rx))?;
            self.emit(EV_ABS, ABS_RY, i32::from(-r.thumb_ry.saturating_neg()))?;
            self.emit(EV_ABS, ABS_Z, i32::from(r.left_trigger))?;
            self.emit(EV_ABS, ABS_RZ, i32::from(r.right_trigger))?;

            self.emit(EV_KEY, BTN_SOUTH, i32::from((r.buttons & 0x1000) != 0))?;
            self.emit(EV_KEY, BTN_EAST, i32::from((r.buttons & 0x2000) != 0))?;
            self.emit(EV_KEY, BTN_WEST, i32::from((r.buttons & 0x4000) != 0))?;
            self.emit(EV_KEY, BTN_NORTH, i32::from((r.buttons & 0x8000) != 0))?;
            self.emit(EV_KEY, BTN_TL, i32::from((r.buttons & 0x0100) != 0))?;
            self.emit(EV_KEY, BTN_TR, i32::from((r.buttons & 0x0200) != 0))?;
            self.emit(EV_KEY, BTN_SELECT, i32::from((r.buttons & 0x0020) != 0))?;
            self.emit(EV_KEY, BTN_START, i32::from((r.buttons & 0x0010) != 0))?;
            self.emit(EV_KEY, BTN_MODE, i32::from((r.buttons & 0x0400) != 0))?;
            self.emit(EV_KEY, BTN_THUMBL, i32::from((r.buttons & 0x0040) != 0))?;
            self.emit(EV_KEY, BTN_THUMBR, i32::from((r.buttons & 0x0080) != 0))?;
            self.emit(EV_SYN, SYN_REPORT, 0)?;
            Ok(())
        }
    }

    impl VirtualXboxOutput for LinuxUinputXbox {
        fn status(&self) -> VirtualOutputStatus {
            VirtualOutputStatus::Active
        }

        fn submit(&mut self, state: &CanonicalInputState) -> Result<(), OutputError> {
            self.submit_raw(XusbReport::from_canonical(state))
        }

        fn release_all(&mut self) {
            let _ = self.submit_raw(XusbReport::default());
        }
    }

    impl Drop for LinuxUinputXbox {
        fn drop(&mut self) {
            self.release_all();
            unsafe {
                libc::ioctl(self.file.as_raw_fd(), UI_DEV_DESTROY as _);
            }
        }
    }
}
