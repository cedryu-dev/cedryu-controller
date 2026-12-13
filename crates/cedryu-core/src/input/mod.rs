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
pub mod blacklist;
pub mod driver;
#[cfg(target_os = "linux")]
mod linux_hidraw;
pub mod manager;
#[cfg(windows)]
mod windows_hid;

use cedryu_common::{CanonicalInputState, Capabilities};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum InputError {
    #[error("HID I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("controller disconnected")]
    Disconnected,
}

#[derive(Debug, Clone)]
pub enum InputEvent {
    Connected {
        name: String,
        capabilities: Capabilities,
    },
    Report(CanonicalInputState),
    Disconnected,
}
