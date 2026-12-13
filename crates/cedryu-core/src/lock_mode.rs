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
use std::time::{Duration, Instant};

/// Monitors OS Lock Screen / UAC Secure Desktop state without hooks or shell execution.
pub struct LockModeMonitor {
    last_checked: Instant,
    cached_locked: bool,
}

impl LockModeMonitor {
    pub fn new() -> Self {
        Self {
            last_checked: Instant::now() - Duration::from_secs(1),
            cached_locked: false,
        }
    }

    pub fn poll(&mut self, now: Instant) -> (bool, bool) {
        if now.saturating_duration_since(self.last_checked) < Duration::from_millis(120) {
            return (self.cached_locked, false);
        }
        self.last_checked = now;
        let locked = detect_lock_or_secure_desktop();
        let changed = locked != self.cached_locked;
        self.cached_locked = locked;
        (locked, changed)
    }
}

fn detect_lock_or_secure_desktop() -> bool {
    #[cfg(windows)]
    {
        windows_detect_secure_desktop()
    }
    #[cfg(target_os = "linux")]
    {
        linux_detect_logind_locked()
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    {
        false
    }
}

#[cfg(windows)]
fn windows_detect_secure_desktop() -> bool {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ACCESS_DENIED};
    use windows_sys::Win32::System::StationsAndDesktops::{
        CloseDesktop, GetUserObjectInformationW, OpenInputDesktop, UOI_NAME,
    };

    const READ_CONTROL: u32 = 0x0002_0000;

    let desk = unsafe { OpenInputDesktop(0, 0, READ_CONTROL) };
    if desk.is_null() {
        // Non-SYSTEM processes receive ERROR_ACCESS_DENIED when Secure Desktop / Lock Screen is active.
        return unsafe { GetLastError() } == ERROR_ACCESS_DENIED;
    }

    let mut name_buf = [0u16; 128];
    let mut needed = 0u32;
    let ok = unsafe {
        GetUserObjectInformationW(
            desk,
            UOI_NAME as i32,
            name_buf.as_mut_ptr() as *mut _,
            (name_buf.len() * 2) as u32,
            &mut needed,
        )
    };
    unsafe { CloseDesktop(desk) };

    if ok == 0 {
        return false;
    }

    let len = name_buf.iter().position(|&c| c == 0).unwrap_or(name_buf.len());
    let name = OsString::from_wide(&name_buf[..len])
        .to_string_lossy()
        .to_ascii_lowercase();

    name == "winlogon" || name == "screen-saver"
}

#[cfg(target_os = "linux")]
fn linux_detect_logind_locked() -> bool {
    use std::fs;
    use std::path::Path;

    let Ok(entries) = fs::read_dir(Path::new("/run/systemd/sessions")) else {
        return false;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Ok(content) = fs::read_to_string(&path) else {
            continue;
        };
        let mut active = false;
        let mut locked = false;
        for line in content.lines() {
            if line == "ACTIVE=1" {
                active = true;
            } else if line == "LOCKED=1" {
                locked = true;
            }
        }
        if active && locked {
            return true;
        }
    }
    false
}
