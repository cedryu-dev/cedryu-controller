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
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ForegroundWindow {
    pub process_name: String,
    pub title: String,
}

pub fn query_foreground_window() -> ForegroundWindow {
    #[cfg(windows)]
    {
        windows_query()
    }
    #[cfg(not(windows))]
    {
        ForegroundWindow::default()
    }
}

#[cfg(windows)]
fn windows_query() -> ForegroundWindow {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::path::Path;
    use std::ptr::null_mut;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
        PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowTextW, GetWindowThreadProcessId,
    };

    let hwnd = unsafe { GetForegroundWindow() };
    if hwnd.is_null() {
        return ForegroundWindow::default();
    }

    let mut title_buf = [0u16; 256];
    let title_len = unsafe { GetWindowTextW(hwnd, title_buf.as_mut_ptr(), title_buf.len() as i32) };
    let title = if title_len > 0 {
        OsString::from_wide(&title_buf[..title_len as usize])
            .to_string_lossy()
            .into_owned()
    } else {
        String::new()
    };

    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, &mut pid) };
    let mut process_name = String::new();
    if pid != 0 {
        let proc_handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if !proc_handle.is_null() {
            let mut path_buf = [0u16; 512];
            let mut size = path_buf.len() as u32;
            let ok = unsafe {
                QueryFullProcessImageNameW(
                    proc_handle,
                    PROCESS_NAME_WIN32,
                    path_buf.as_mut_ptr(),
                    &mut size,
                )
            };
            unsafe { CloseHandle(proc_handle) };
            if ok != 0 && size > 0 {
                let full =
                    OsString::from_wide(&path_buf[..size as usize]).to_string_lossy().into_owned();
                if let Some(name) = Path::new(&full).file_name().and_then(|n| n.to_str()) {
                    process_name = name.to_string();
                }
            }
        }
    }

    ForegroundWindow {
        process_name,
        title,
    }
}
