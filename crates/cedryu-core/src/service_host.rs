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
use cedryu_common::config::{default_config_path, CedryuConfig};
use std::process::ExitCode;
use std::sync::atomic::AtomicBool;

#[cfg(windows)]
pub fn run_as_windows_service(shutdown: &'static AtomicBool) -> ExitCode {
    windows_service::run_dispatcher(shutdown)
}

#[cfg(windows)]
pub fn install_windows_service() -> Result<(), String> {
    windows_service::install_service()
}

#[cfg(windows)]
pub fn uninstall_windows_service() -> Result<(), String> {
    windows_service::uninstall_service()
}

#[cfg(not(windows))]
pub fn run_as_windows_service(_shutdown: &'static AtomicBool) -> ExitCode {
    eprintln!("--service is only used by Windows Service Control Manager; use systemd on Linux");
    ExitCode::FAILURE
}

#[cfg(not(windows))]
pub fn install_windows_service() -> Result<(), String> {
    Err("Windows Service registration is unsupported on this OS; install packaging/linux/cedryu-core.service".to_string())
}

#[cfg(not(windows))]
pub fn uninstall_windows_service() -> Result<(), String> {
    Err("Windows Service removal is unsupported on this OS".to_string())
}

#[cfg(windows)]
mod windows_service {
    use super::*;
    use crate::service::CoreService;
    use std::ffi::{c_void, OsStr};
    use std::mem::zeroed;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};
    use std::sync::atomic::Ordering;
    use std::sync::OnceLock;
    use windows_sys::Win32::Foundation::NO_ERROR;
    use windows_sys::Win32::System::Services::{
        CloseServiceHandle, CreateServiceW, DeleteService, OpenSCManagerW, OpenServiceW,
        RegisterServiceCtrlHandlerExW, SetServiceStatus, StartServiceCtrlDispatcherW,
        SC_MANAGER_ALL_ACCESS, SERVICE_ACCEPT_SHUTDOWN, SERVICE_ACCEPT_STOP, SERVICE_ALL_ACCESS,
        SERVICE_AUTO_START, SERVICE_CONTROL_INTERROGATE, SERVICE_CONTROL_SHUTDOWN,
        SERVICE_CONTROL_STOP, SERVICE_ERROR_NORMAL, SERVICE_RUNNING, SERVICE_START_PENDING,
        SERVICE_STATUS, SERVICE_STATUS_HANDLE, SERVICE_STOPPED, SERVICE_STOP_PENDING,
        SERVICE_TABLE_ENTRYW, SERVICE_WIN32_OWN_PROCESS,
    };

    const SERVICE_NAME: &str = "CedryuControllerCore";
    const SERVICE_DISPLAY: &str = "Cedryu Controller Core Service";

    static SHUTDOWN_REF: OnceLock<&'static AtomicBool> = OnceLock::new();
    static mut STATUS_HANDLE: SERVICE_STATUS_HANDLE = null_mut();

    fn wide(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn update_status(state: u32, controls_accepted: u32, exit_code: u32) {
        let status = SERVICE_STATUS {
            dwServiceType: SERVICE_WIN32_OWN_PROCESS,
            dwCurrentState: state,
            dwControlsAccepted: controls_accepted,
            dwWin32ExitCode: exit_code,
            dwServiceSpecificExitCode: 0,
            dwCheckPoint: 0,
            dwWaitHint: 0,
        };
        unsafe {
            if !STATUS_HANDLE.is_null() {
                SetServiceStatus(STATUS_HANDLE, &status);
            }
        }
    }

    unsafe extern "system" fn ctrl_handler(
        control: u32,
        _event_type: u32,
        _event_data: *mut c_void,
        _context: *mut c_void,
    ) -> u32 {
        match control {
            SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN => {
                update_status(SERVICE_STOP_PENDING, 0, NO_ERROR);
                if let Some(flag) = SHUTDOWN_REF.get() {
                    flag.store(true, Ordering::Release);
                }
                NO_ERROR
            }
            SERVICE_CONTROL_INTERROGATE => NO_ERROR,
            _ => NO_ERROR,
        }
    }

    unsafe extern "system" fn service_main(_argc: u32, _argv: *mut *mut u16) {
        let name = wide(SERVICE_NAME);
        STATUS_HANDLE =
            RegisterServiceCtrlHandlerExW(name.as_ptr(), Some(ctrl_handler), null_mut());
        if STATUS_HANDLE.is_null() {
            return;
        }

        update_status(SERVICE_START_PENDING, 0, NO_ERROR);

        let cfg_path = default_config_path();
        let config = CedryuConfig::load_or_default(&cfg_path).unwrap_or_default();
        let Ok(mut svc) = CoreService::start(config) else {
            update_status(SERVICE_STOPPED, 0, 1);
            return;
        };

        update_status(
            SERVICE_RUNNING,
            SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN,
            NO_ERROR,
        );

        if let Some(flag) = SHUTDOWN_REF.get() {
            svc.run(flag);
        }
        update_status(SERVICE_STOPPED, 0, NO_ERROR);
    }

    pub fn run_dispatcher(shutdown: &'static AtomicBool) -> ExitCode {
        let _ = SHUTDOWN_REF.set(shutdown);
        let mut name = wide(SERVICE_NAME);
        let table = [
            SERVICE_TABLE_ENTRYW {
                lpServiceName: name.as_mut_ptr(),
                lpServiceProc: Some(service_main),
            },
            unsafe { zeroed() },
        ];
        let ok = unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) };
        if ok == 0 {
            eprintln!(
                "StartServiceCtrlDispatcherW failed: {}",
                std::io::Error::last_os_error()
            );
            return ExitCode::FAILURE;
        }
        ExitCode::SUCCESS
    }

    pub fn install_service() -> Result<(), String> {
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let bin_cmd = format!("\"{}\" --service", exe.display());
        let name_w = wide(SERVICE_NAME);
        let display_w = wide(SERVICE_DISPLAY);
        let bin_w = wide(&bin_cmd);

        let scm = unsafe { OpenSCManagerW(null(), null(), SC_MANAGER_ALL_ACCESS) };
        if scm.is_null() {
            return Err(format!(
                "OpenSCManagerW failed (Administrator required): {}",
                std::io::Error::last_os_error()
            ));
        }

        let svc = unsafe {
            CreateServiceW(
                scm,
                name_w.as_ptr(),
                display_w.as_ptr(),
                SERVICE_ALL_ACCESS,
                SERVICE_WIN32_OWN_PROCESS,
                SERVICE_AUTO_START,
                SERVICE_ERROR_NORMAL,
                bin_w.as_ptr(),
                null(),
                null_mut(),
                null(),
                null(),
                null(),
            )
        };
        if svc.is_null() {
            let err = std::io::Error::last_os_error();
            unsafe { CloseServiceHandle(scm) };
            return Err(format!("CreateServiceW failed: {err}"));
        }

        unsafe {
            CloseServiceHandle(svc);
            CloseServiceHandle(scm);
        }
        Ok(())
    }

    pub fn uninstall_service() -> Result<(), String> {
        let name_w = wide(SERVICE_NAME);
        let scm = unsafe { OpenSCManagerW(null(), null(), SC_MANAGER_ALL_ACCESS) };
        if scm.is_null() {
            return Err(format!(
                "OpenSCManagerW failed (Administrator required): {}",
                std::io::Error::last_os_error()
            ));
        }

        let svc = unsafe { OpenServiceW(scm, name_w.as_ptr(), SERVICE_ALL_ACCESS) };
        if svc.is_null() {
            let err = std::io::Error::last_os_error();
            unsafe { CloseServiceHandle(scm) };
            return Err(format!("OpenServiceW failed: {err}"));
        }

        let ok = unsafe { DeleteService(svc) };
        let err = std::io::Error::last_os_error();
        unsafe {
            CloseServiceHandle(svc);
            CloseServiceHandle(scm);
        }
        if ok == 0 {
            return Err(format!("DeleteService failed: {err}"));
        }
        Ok(())
    }
}
