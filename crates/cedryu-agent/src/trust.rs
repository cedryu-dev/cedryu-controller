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
use cedryu_common::profile::ProfileAction;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

/// Zero-trust approval store: imported ShellExec, Webhook, and .rhai actions are disabled
/// by default until their SHA-256 digest is explicitly approved by the user.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct TrustStore {
    pub approved_sha256: BTreeSet<String>,
}

impl TrustStore {
    pub fn default_path() -> PathBuf {
        #[cfg(windows)]
        {
            if let Some(app_data) = std::env::var_os("APPDATA") {
                return PathBuf::from(app_data)
                    .join("cedryu-controller")
                    .join("trusted_hashes.json");
            }
            PathBuf::from("trusted_hashes.json")
        }
        #[cfg(not(windows))]
        {
            if let Some(home) = std::env::var_os("HOME") {
                return PathBuf::from(home)
                    .join(".config")
                    .join("cedryu-controller")
                    .join("trusted_hashes.json");
            }
            PathBuf::from("trusted_hashes.json")
        }
    }

    pub fn load_or_default(path: &Path) -> Self {
        let Ok(raw) = fs::read_to_string(path) else {
            return Self::default();
        };
        serde_json::from_str(&raw).unwrap_or_default()
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        fs::write(path, json)
    }

    pub fn is_action_approved(&self, action: &ProfileAction) -> bool {
        if !action.requires_trust_approval() {
            return true;
        }
        let Some(computed) = action.canonical_sha256() else {
            return false;
        };
        // If the profile pins a sha256, require it to match the computed hash as well.
        let pinned_matches = match action {
            ProfileAction::ShellExec { sha256, .. }
            | ProfileAction::Webhook { sha256, .. }
            | ProfileAction::RhaiScript { sha256, .. } => sha256
                .as_ref()
                .map_or(true, |p| p.eq_ignore_ascii_case(&computed)),
            _ => true,
        };
        pinned_matches && self.approved_sha256.contains(&computed)
    }

    pub fn approve(&mut self, sha256_hex: String) {
        self.approved_sha256.insert(sha256_hex.to_ascii_lowercase());
    }

    pub fn revoke(&mut self, sha256_hex: &str) {
        self.approved_sha256.remove(&sha256_hex.to_ascii_lowercase());
    }
}
