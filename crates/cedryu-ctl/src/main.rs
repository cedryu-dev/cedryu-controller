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
mod ipc_client;

use clap::{Args, Parser, Subcommand};
use cedryu_common::{
    IpcCommand, IpcPayload, IpcRequest, IpcResult, VirtualOutputStatus, APP_VERSION,
};
use std::process::ExitCode;

#[derive(Debug, Parser)]
#[command(
    name = "cedryu-ctl",
    version = APP_VERSION,
    about = "Control CLI for the cedryu-core daemon"
)]
struct Cli {
    /// Override the local IPC endpoint path/pipe name
    #[arg(long, global = true)]
    endpoint: Option<String>,

    /// Output raw JSON response
    #[arg(long, global = true)]
    json: bool,

    #[command(subcommand)]
    command: Command,
}

#[derive(Debug, Subcommand)]
enum Command {
    /// Query current cedryu-core daemon status
    Status,
    /// Toggle or explicitly set controller-to-mouse mode
    ToggleMouse(ToggleMouseArgs),
}

#[derive(Debug, Args)]
#[group(multiple = false)]
struct ToggleMouseArgs {
    /// Explicitly enable mouse mode
    #[arg(long)]
    enable: bool,
    /// Explicitly disable mouse mode
    #[arg(long)]
    disable: bool,
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let ipc_cmd = match &cli.command {
        Command::Status => IpcCommand::GetStatus,
        Command::ToggleMouse(args) => {
            let enabled = if args.enable {
                Some(true)
            } else if args.disable {
                Some(false)
            } else {
                None
            };
            IpcCommand::ToggleMouse { enabled }
        }
    };

    let req = IpcRequest::new(1, ipc_cmd);
    let resp = match ipc_client::send_request(cli.endpoint.as_deref(), &req) {
        Ok(resp) => resp,
        Err(err) => {
            eprintln!("error: {err}");
            return ExitCode::FAILURE;
        }
    };

    if cli.json {
        match serde_json::to_string_pretty(&resp) {
            Ok(out) => println!("{out}"),
            Err(err) => {
                eprintln!("error: failed to serialize response: {err}");
                return ExitCode::FAILURE;
            }
        }
        return match resp.result {
            IpcResult::Ok(_) => ExitCode::SUCCESS,
            IpcResult::Error { .. } => ExitCode::FAILURE,
        };
    }

    match resp.result {
        IpcResult::Ok(IpcPayload::Status(st)) => {
            let xbox = match st.virtual_xbox_status {
                VirtualOutputStatus::Active => "active".to_string(),
                VirtualOutputStatus::Disabled => "disabled".to_string(),
                VirtualOutputStatus::FallbackDisabled { reason } => {
                    format!("fallback-disabled ({reason})")
                }
            };
            let controller = if st.controller_connected {
                st.controller_name.unwrap_or_else(|| "connected".to_string())
            } else {
                "disconnected".to_string()
            };
            println!("cedryu-core v{}", st.version);
            println!("controller    : {controller}");
            println!("mouse_enabled : {}", st.mouse_enabled);
            println!("virtual_xbox  : {xbox}");
            println!("watchdog_trip : {}", st.watchdog_tripped);
            println!("safe_mode     : {}", st.safe_mode);
            println!("lock_safe_mode: {}", st.lock_safe_mode);
            println!("rescue_layer  : {}", st.rescue_layer_active);
            println!("panic_count   : {}", st.panic_triggered_count);
            for slot in &st.slots {
                if slot.connected {
                    println!(
                        "slot {}        : {} ({})",
                        slot.slot + 1,
                        slot.device_name.as_deref().unwrap_or("unknown"),
                        slot.driver.as_deref().unwrap_or("generic")
                    );
                }
            }
            ExitCode::SUCCESS
        }
        IpcResult::Ok(IpcPayload::InputSnapshot { slot, input }) => {
            println!("slot {}: {:?}", slot + 1, input);
            ExitCode::SUCCESS
        }
        IpcResult::Ok(IpcPayload::MouseToggled { mouse_enabled }) => {
            println!("mouse_enabled: {mouse_enabled}");
            ExitCode::SUCCESS
        }
        IpcResult::Ok(IpcPayload::Ack) => {
            println!("ok");
            ExitCode::SUCCESS
        }
        IpcResult::Error { code, message } => {
            eprintln!("daemon error ({code:?}): {message}");
            ExitCode::FAILURE
        }
    }
}
