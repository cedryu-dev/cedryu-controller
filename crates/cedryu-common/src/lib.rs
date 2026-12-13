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
pub mod config;
pub mod input;
pub mod ipc;
pub mod profile;

pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

pub use config::CedryuConfig;
pub use input::{
    Button, ButtonSet, CanonicalInputState, Capabilities, GyroSample, StickPair, TouchPoint,
    TouchpadState,
};
pub use ipc::{
    DaemonStatus, IpcCommand, IpcErrorCode, IpcPayload, IpcRequest, IpcResponse, SlotStatus,
    VirtualOutputStatus, IPC_PROTOCOL_VERSION,
};
pub use profile::{
    ActionLayer, ConditionRule, CurveNode, DeadzoneConfig, DeadzoneShape, DualStageTrigger,
    GyroConfig, MouseRegionConfig, PressMode, ProfileAction, ProfileDocument, SplineCurve,
    TouchpadConfig, TouchpadMode,
};

pub use ipc::IpcResult;
