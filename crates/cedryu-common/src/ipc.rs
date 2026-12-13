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
use crate::input::CanonicalInputState;
use serde::{Deserialize, Serialize};
use std::io::{BufRead, Write};
use thiserror::Error;

pub const IPC_PROTOCOL_VERSION: u32 = 1;
pub const MAX_IPC_FRAME_BYTES: usize = 64 * 1024;

#[derive(Debug, Error)]
pub enum IpcError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("IPC frame exceeds maximum size ({MAX_IPC_FRAME_BYTES} bytes)")]
    FrameTooLarge,
    #[error("IPC peer closed connection")]
    Disconnected,
    #[error("unsupported IPC protocol version {0} (expected {IPC_PROTOCOL_VERSION})")]
    VersionMismatch(u32),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IpcRequest {
    pub version: u32,
    pub id: u64,
    pub command: IpcCommand,
}

impl IpcRequest {
    pub fn new(id: u64, command: IpcCommand) -> Self {
        Self {
            version: IPC_PROTOCOL_VERSION,
            id,
            command,
        }
    }
}

/// Allowed control commands over authenticated local IPC.
/// Note: Arbitrary key-injection commands are intentionally forbidden by security policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum IpcCommand {
    GetStatus,
    GetInputSnapshot { slot: u8 },
    ToggleMouse { enabled: Option<bool> },
    Heartbeat,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct IpcResponse {
    pub version: u32,
    pub id: u64,
    pub result: IpcResult,
}

impl IpcResponse {
    pub fn ok(id: u64, payload: IpcPayload) -> Self {
        Self {
            version: IPC_PROTOCOL_VERSION,
            id,
            result: IpcResult::Ok(payload),
        }
    }

    pub fn err(id: u64, code: IpcErrorCode, message: impl Into<String>) -> Self {
        Self {
            version: IPC_PROTOCOL_VERSION,
            id,
            result: IpcResult::Error {
                code,
                message: message.into(),
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", content = "data", rename_all = "snake_case")]
pub enum IpcResult {
    Ok(IpcPayload),
    Error { code: IpcErrorCode, message: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IpcErrorCode {
    VersionMismatch,
    InvalidRequest,
    InternalError,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "payload", rename_all = "snake_case")]
pub enum IpcPayload {
    Status(DaemonStatus),
    InputSnapshot {
        slot: u8,
        input: Option<CanonicalInputState>,
    },
    MouseToggled {
        mouse_enabled: bool,
    },
    Ack,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum VirtualOutputStatus {
    Active,
    FallbackDisabled { reason: String },
    Disabled,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlotStatus {
    pub slot: u8,
    pub connected: bool,
    pub device_name: Option<String>,
    pub driver: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DaemonStatus {
    pub version: String,
    pub mouse_enabled: bool,
    pub virtual_xbox_status: VirtualOutputStatus,
    pub controller_connected: bool,
    pub controller_name: Option<String>,
    pub slots: Vec<SlotStatus>,
    pub watchdog_tripped: bool,
    pub panic_triggered_count: u64,
    pub safe_mode: bool,
    pub lock_safe_mode: bool,
    pub rescue_layer_active: bool,
}

/// Returns the default OS-specific local IPC endpoint.
pub fn default_ipc_endpoint() -> String {
    #[cfg(windows)]
    {
        r"\\.\pipe\cedryu-controller-v1".to_string()
    }
    #[cfg(not(windows))]
    {
        if let Ok(runtime_dir) = std::env::var("XDG_RUNTIME_DIR") {
            if !runtime_dir.is_empty() {
                return format!("{runtime_dir}/cedryu-controller.sock");
            }
        }
        format!("/tmp/cedryu-controller-{}.sock", unsafe_uid_fallback())
    }
}

#[cfg(not(windows))]
fn unsafe_uid_fallback() -> u32 {
    std::env::var("UID")
        .ok()
        .and_then(|v| v.parse::<u32>().ok())
        .unwrap_or(1000)
}

/// Writes a single newline-delimited JSON frame with size check.
pub fn write_frame<W: Write, T: Serialize>(writer: &mut W, value: &T) -> Result<(), IpcError> {
    let mut encoded = serde_json::to_vec(value)?;
    if encoded.len() + 1 > MAX_IPC_FRAME_BYTES {
        return Err(IpcError::FrameTooLarge);
    }
    encoded.push(b'\n');
    writer.write_all(&encoded)?;
    writer.flush()?;
    Ok(())
}

/// Reads a single newline-delimited JSON frame with bounded allocation.
pub fn read_frame<R: BufRead, T: for<'de> Deserialize<'de>>(reader: &mut R) -> Result<T, IpcError> {
    let mut buf = Vec::with_capacity(256);
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            if buf.is_empty() {
                return Err(IpcError::Disconnected);
            }
            break;
        }
        if let Some(pos) = available.iter().position(|&b| b == b'\n') {
            if buf.len() + pos + 1 > MAX_IPC_FRAME_BYTES {
                return Err(IpcError::FrameTooLarge);
            }
            buf.extend_from_slice(&available[..pos]);
            reader.consume(pos + 1);
            break;
        } else {
            if buf.len() + available.len() > MAX_IPC_FRAME_BYTES {
                return Err(IpcError::FrameTooLarge);
            }
            let len = available.len();
            buf.extend_from_slice(available);
            reader.consume(len);
        }
    }
    Ok(serde_json::from_slice(&buf)?)
}
