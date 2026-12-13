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
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

pub const CONFIG_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("failed to read config file: {0}")]
    Io(#[from] std::io::Error),
    #[error("failed to parse config JSON: {0}")]
    Json(#[from] serde_json::Error),
    #[error("unsupported config schema version {0} (expected <= {CONFIG_SCHEMA_VERSION})")]
    UnsupportedSchemaVersion(u32),
}

/// Phase 1 baseline configuration schema for `cedryu-core`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CedryuConfig {
    pub schema_version: u32,
    pub mouse_enabled: bool,
    pub mouse_sensitivity: f32,
    pub stick_deadzone: f32,
    pub virtual_xbox_enabled: bool,
    pub watchdog_timeout_ms: u64,
    pub panic_combo_hold_ms: u64,
    pub ipc_endpoint: Option<String>,
}

impl Default for CedryuConfig {
    fn default() -> Self {
        Self {
            schema_version: CONFIG_SCHEMA_VERSION,
            mouse_enabled: true,
            mouse_sensitivity: 14.0,
            stick_deadzone: 0.15,
            virtual_xbox_enabled: true,
            watchdog_timeout_ms: 200,
            panic_combo_hold_ms: 3000,
            ipc_endpoint: None,
        }
    }
}

impl CedryuConfig {
    /// Validates and clamps Phase 1 configuration bounds.
    pub fn validate(&mut self) -> Result<(), ConfigError> {
        if self.schema_version > CONFIG_SCHEMA_VERSION {
            return Err(ConfigError::UnsupportedSchemaVersion(self.schema_version));
        }
        self.mouse_sensitivity = self.mouse_sensitivity.clamp(1.0, 100.0);
        self.stick_deadzone = self.stick_deadzone.clamp(0.0, 0.5);
        self.watchdog_timeout_ms = self.watchdog_timeout_ms.clamp(50, 5000);
        self.panic_combo_hold_ms = self.panic_combo_hold_ms.clamp(1000, 10_000);
        Ok(())
    }

    pub fn load_from_file(path: &Path) -> Result<Self, ConfigError> {
        let raw = fs::read_to_string(path)?;
        let mut cfg: Self = serde_json::from_str(&raw)?;
        cfg.validate()?;
        Ok(cfg)
    }

    pub fn load_or_default(path: &Path) -> Result<Self, ConfigError> {
        if !path.exists() {
            return Ok(Self::default());
        }
        Self::load_from_file(path)
    }

    pub fn save_to_file(&self, path: &Path) -> Result<(), ConfigError> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        fs::write(path, json)?;
        Ok(())
    }
}

/// Returns the default per-user configuration file path for the current OS.
pub fn default_config_path() -> PathBuf {
    #[cfg(windows)]
    {
        if let Some(app_data) = std::env::var_os("APPDATA") {
            return PathBuf::from(app_data)
                .join("cedryu-controller")
                .join("config.json");
        }
        PathBuf::from("cedryu-config.json")
    }
    #[cfg(not(windows))]
    {
        if let Some(xdg) = std::env::var_os("XDG_CONFIG_HOME") {
            return PathBuf::from(xdg)
                .join("cedryu-controller")
                .join("config.json");
        }
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home)
                .join(".config")
                .join("cedryu-controller")
                .join("config.json");
        }
        PathBuf::from("cedryu-config.json")
    }
}
