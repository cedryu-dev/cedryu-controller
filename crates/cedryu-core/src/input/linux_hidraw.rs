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
use super::driver::{MICROSOFT_VID, NINTENDO_VID, SONY_VID};
use super::manager::{DiscoveredDevice, RawHidTransport};
use super::InputError;
use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::Read;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::AsRawFd;
use std::path::Path;

#[repr(C)]
struct HidrawDevInfo {
    bustype: u32,
    vendor: i16,
    product: i16,
}

const HIDIOCGRAWINFO: libc::c_ulong = 0x8008_4803;

struct LinuxHidrawTransport {
    file: File,
    path: String,
    vid: u16,
    pid: u16,
    name: String,
}

impl RawHidTransport for LinuxHidrawTransport {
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
        match self.file.read(buf) {
            Ok(0) => Err(InputError::Disconnected),
            Ok(n) => Ok(Some(n)),
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => Ok(None),
            Err(err)
                if matches!(
                    err.raw_os_error(),
                    Some(libc::ENODEV) | Some(libc::EIO) | Some(libc::ENXIO)
                ) =>
            {
                Err(InputError::Disconnected)
            }
            Err(err) => Err(InputError::Io(err)),
        }
    }
}

pub(crate) fn discover_new_devices(active_ids: &HashSet<String>) -> Vec<DiscoveredDevice> {
    let mut out = Vec::new();
    let Ok(entries) = fs::read_dir(Path::new("/dev")) else {
        return out;
    };

    for entry in entries.flatten() {
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if !name_str.starts_with("hidraw") {
            continue;
        }
        let path_str = entry.path().to_string_lossy().into_owned();
        if active_ids.contains(&path_str) {
            continue;
        }

        let Ok(file) = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(entry.path())
        else {
            continue;
        };

        let mut info = HidrawDevInfo {
            bustype: 0,
            vendor: 0,
            product: 0,
        };
        let rc = unsafe { libc::ioctl(file.as_raw_fd(), HIDIOCGRAWINFO as _, &mut info) };
        if rc < 0 {
            continue;
        }
        let vid = info.vendor as u16;
        let pid = info.product as u16;
        if !matches!(vid, NINTENDO_VID | SONY_VID | MICROSOFT_VID | 0x2DC8) {
            continue;
        }

        let prod_name = format!("hidraw ({vid:04X}:{pid:04X})");
        if is_self_loop_device(vid, pid, &path_str, &prod_name) {
            continue;
        }

        out.push(DiscoveredDevice {
            transport: Box::new(LinuxHidrawTransport {
                file,
                path: path_str,
                vid,
                pid,
                name: prod_name,
            }),
        });
    }
    out
}
