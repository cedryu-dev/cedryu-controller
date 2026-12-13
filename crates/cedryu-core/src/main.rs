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
mod input;
mod ipc;
mod lock_mode;
mod output;
mod rescue;
mod safety;
mod service;
mod service_host;

use cedryu_common::config::{default_config_path, CedryuConfig};
use cedryu_common::APP_VERSION;
use service::CoreService;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use tracing_subscriber::EnvFilter;

static SHUTDOWN: AtomicBool = AtomicBool::new(false);

fn install_ctrl_c_handler() {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;
        unsafe extern "system" fn handler(_ctrl_type: u32) -> i32 {
            SHUTDOWN.store(true, Ordering::Release);
            1
        }
        unsafe {
            SetConsoleCtrlHandler(Some(handler), 1);
        }
    }

    #[cfg(target_os = "linux")]
    {
        extern "C" fn handler(_sig: libc::c_int) {
            SHUTDOWN.store(true, Ordering::Release);
        }
        unsafe {
            libc::signal(libc::SIGINT, handler as libc::sighandler_t);
            libc::signal(libc::SIGTERM, handler as libc::sighandler_t);
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|a| a == "--install-service") {
        return match service_host::install_windows_service() {
            Ok(()) => {
                println!("CedryuControllerCore Windows Service installed");
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("error: {err}");
                ExitCode::FAILURE
            }
        };
    }

    if args.iter().any(|a| a == "--uninstall-service") {
        return match service_host::uninstall_windows_service() {
            Ok(()) => {
                println!("CedryuControllerCore Windows Service uninstalled");
                ExitCode::SUCCESS
            }
            Err(err) => {
                eprintln!("error: {err}");
                ExitCode::FAILURE
            }
        };
    }

    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();

    if args.iter().any(|a| a == "--service") {
        return service_host::run_as_windows_service(&SHUTDOWN);
    }

    install_ctrl_c_handler();

    let cfg_path = default_config_path();
    let config = match CedryuConfig::load_or_default(&cfg_path) {
        Ok(cfg) => cfg,
        Err(err) => {
            tracing::error!(path = %cfg_path.display(), %err, "failed to load config");
            return ExitCode::FAILURE;
        }
    };

    tracing::info!(version = APP_VERSION, config = %cfg_path.display(), "starting cedryu-core");

    let mut svc = match CoreService::start(config) {
        Ok(svc) => svc,
        Err(err) => {
            tracing::error!(%err, "failed to start cedryu-core");
            return ExitCode::FAILURE;
        }
    };

    svc.run(&SHUTDOWN);
    ExitCode::SUCCESS
}
