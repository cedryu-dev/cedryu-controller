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
use super::blacklist::is_self_loop_device;
use super::driver::{MICROSOFT_VID, NINTENDO_VID, SONY_VID, SWITCH_PRO_PID};
use super::manager::{DiscoveredDevice, RawHidTransport};
use super::InputError;
use std::collections::HashSet;
use std::ffi::OsString;
use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStringExt;
use std::ptr::{null, null_mut};
use windows_sys::core::GUID;
use windows_sys::Win32::Devices::DeviceAndDriverInstallation::{
    SetupDiDestroyDeviceInfoList, SetupDiEnumDeviceInterfaces, SetupDiGetClassDevsW,
    SetupDiGetDeviceInterfaceDetailW, DIGCF_DEVICEINTERFACE, DIGCF_PRESENT,
    SP_DEVICE_INTERFACE_DATA, SP_DEVICE_INTERFACE_DETAIL_DATA_W,
};
use windows_sys::Win32::Devices::HumanInterfaceDevice::{
    HidD_GetAttributes, HidD_GetHidGuid, HidD_GetProductString, HIDD_ATTRIBUTES,
};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_DEVICE_NOT_CONNECTED, ERROR_GEN_FAILURE, ERROR_IO_PENDING,
    ERROR_NO_MORE_ITEMS, GENERIC_READ, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0,
};
use windows_sys::Win32::Storage::FileSystem::{
    CreateFileW, ReadFile, FILE_ATTRIBUTE_NORMAL, FILE_FLAG_OVERLAPPED, FILE_SHARE_READ,
    FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows_sys::Win32::System::IO::{CancelIo, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

struct WindowsHidTransport {
    handle: HANDLE,
    event: HANDLE,
    path: String,
    vid: u16,
    pid: u16,
    name: String,
    pending_read: bool,
    overlapped: Box<OVERLAPPED>,
    read_buf: [u8; 64],
}

unsafe impl Send for WindowsHidTransport {}

impl Drop for WindowsHidTransport {
    fn drop(&mut self) {
        unsafe {
            if self.pending_read && self.handle != INVALID_HANDLE_VALUE {
                CancelIo(self.handle);
            }
            if !self.event.is_null() {
                CloseHandle(self.event);
            }
            if self.handle != INVALID_HANDLE_VALUE && !self.handle.is_null() {
                CloseHandle(self.handle);
            }
        }
    }
}

impl RawHidTransport for WindowsHidTransport {
    fn unique_id(&self) -> &str {
        &self.path
    }

    fn vid_pid(&self) -> (u16, u16) {
        (self.vid, self.pid)
    }

    fn product_name(&self) -> &str {
        &self.name
    }

    fn read_nonblocking(&mut self, buf: &mut [u8]) -> Result<Option<usize>, InputError> {
        if !self.pending_read {
            *self.overlapped = unsafe { zeroed() };
            self.overlapped.hEvent = self.event;
            let mut read_bytes = 0u32;
            let ok = unsafe {
                ReadFile(
                    self.handle,
                    self.read_buf.as_mut_ptr(),
                    self.read_buf.len() as u32,
                    &mut read_bytes,
                    self.overlapped.as_mut() as *mut OVERLAPPED,
                )
            };
            if ok == 0 {
                let err = unsafe { GetLastError() };
                if err == ERROR_IO_PENDING {
                    self.pending_read = true;
                } else if err == ERROR_DEVICE_NOT_CONNECTED || err == ERROR_GEN_FAILURE {
                    return Err(InputError::Disconnected);
                } else {
                    return Err(InputError::Io(std::io::Error::from_raw_os_error(err as i32)));
                }
            } else if read_bytes > 0 {
                let n = (read_bytes as usize).min(buf.len());
                buf[..n].copy_from_slice(&self.read_buf[..n]);
                return Ok(Some(n));
            }
        }

        if self.pending_read {
            let wait = unsafe { WaitForSingleObject(self.event, 0) };
            if wait == WAIT_OBJECT_0 {
                let mut transferred = 0u32;
                let ok = unsafe {
                    GetOverlappedResult(
                        self.handle,
                        self.overlapped.as_ref() as *const OVERLAPPED,
                        &mut transferred,
                        0,
                    )
                };
                self.pending_read = false;
                if ok == 0 {
                    let err = unsafe { GetLastError() };
                    if err == ERROR_DEVICE_NOT_CONNECTED || err == ERROR_GEN_FAILURE {
                        return Err(InputError::Disconnected);
                    }
                    return Err(InputError::Io(std::io::Error::from_raw_os_error(err as i32)));
                }
                if transferred > 0 {
                    let n = (transferred as usize).min(buf.len());
                    buf[..n].copy_from_slice(&self.read_buf[..n]);
                    return Ok(Some(n));
                }
            }
        }

        Ok(None)
    }
}

pub(crate) fn discover_new_devices(active_ids: &HashSet<String>) -> Vec<DiscoveredDevice> {
    let mut hid_guid: GUID = unsafe { zeroed() };
    unsafe { HidD_GetHidGuid(&mut hid_guid) };

    let dev_info = unsafe {
        SetupDiGetClassDevsW(
            &hid_guid,
            null(),
            null_mut(),
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        )
    };
    if dev_info == INVALID_HANDLE_VALUE as isize {
        return Vec::new();
    }

    let mut result = Vec::new();
    let mut index = 0u32;

    loop {
        let mut iface_data: SP_DEVICE_INTERFACE_DATA = unsafe { zeroed() };
        iface_data.cbSize = size_of::<SP_DEVICE_INTERFACE_DATA>() as u32;
        let ok = unsafe {
            SetupDiEnumDeviceInterfaces(dev_info, null(), &hid_guid, index, &mut iface_data)
        };
        index += 1;
        if ok == 0 {
            if unsafe { GetLastError() } == ERROR_NO_MORE_ITEMS {
                break;
            }
            continue;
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
            continue;
        }

        let mut detail_buf = vec![0u8; required_size as usize];
        let detail_ptr = detail_buf.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
        unsafe {
            (*detail_ptr).cbSize = size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
        }

        let detail_ok = unsafe {
            SetupDiGetDeviceInterfaceDetailW(
                dev_info,
                &iface_data,
                detail_ptr,
                required_size,
                null_mut(),
                null_mut(),
            )
        };
        if detail_ok == 0 {
            continue;
        }

        let path_ptr = unsafe { (*detail_ptr).DevicePath.as_ptr() };
        let path_str = unsafe {
            let mut len = 0usize;
            while *path_ptr.add(len) != 0 {
                len += 1;
            }
            OsString::from_wide(std::slice::from_raw_parts(path_ptr, len))
                .to_string_lossy()
                .into_owned()
        };

        if active_ids.contains(&path_str) {
            continue;
        }

        let handle = unsafe {
            CreateFileW(
                path_ptr,
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                null(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OVERLAPPED,
                null_mut(),
            )
        };
        if handle == INVALID_HANDLE_VALUE {
            continue;
        }

        let mut attrs: HIDD_ATTRIBUTES = unsafe { zeroed() };
        attrs.Size = size_of::<HIDD_ATTRIBUTES>() as u32;
        if unsafe { HidD_GetAttributes(handle, &mut attrs) } == 0 {
            unsafe { CloseHandle(handle) };
            continue;
        }

        let is_supported_vid = matches!(
            attrs.VendorID,
            NINTENDO_VID | SONY_VID | MICROSOFT_VID | 0x2DC8
        ) || (attrs.VendorID == NINTENDO_VID && attrs.ProductID == SWITCH_PRO_PID);
        if !is_supported_vid {
            unsafe { CloseHandle(handle) };
            continue;
        }

        let name = read_product_name(handle)
            .unwrap_or_else(|| format!("HID Gamepad ({:04X}:{:04X})", attrs.VendorID, attrs.ProductID));

        if is_self_loop_device(attrs.VendorID, attrs.ProductID, &path_str, &name) {
            unsafe { CloseHandle(handle) };
            continue;
        }

        let event = unsafe { CreateEventW(null(), 1, 0, null()) };
        if event.is_null() {
            unsafe { CloseHandle(handle) };
            continue;
        }

        result.push(DiscoveredDevice {
            transport: Box::new(WindowsHidTransport {
                handle,
                event,
                path: path_str,
                vid: attrs.VendorID,
                pid: attrs.ProductID,
                name,
                pending_read: false,
                overlapped: Box::new(unsafe { zeroed() }),
                read_buf: [0u8; 64],
            }),
        });
    }

    unsafe { SetupDiDestroyDeviceInfoList(dev_info) };
    result
}

fn read_product_name(handle: HANDLE) -> Option<String> {
    let mut buf = [0u16; 128];
    let ok =
        unsafe { HidD_GetProductString(handle, buf.as_mut_ptr() as *mut _, (buf.len() * 2) as u32) };
    if ok == 0 {
        return None;
    }
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    if len == 0 {
        return None;
    }
    Some(OsString::from_wide(&buf[..len]).to_string_lossy().into_owned())
}
