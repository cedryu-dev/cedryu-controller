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
use crate::input::Button;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use thiserror::Error;

pub const PROFILE_SCHEMA_VERSION: u32 = 1;

#[derive(Debug, Error)]
pub enum ProfileError {
    #[error("profile I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("profile JSON parse error at {path}: {source}")]
    Json {
        path: PathBuf,
        #[source]
        source: serde_json::Error,
    },
    #[error("circular profile inheritance detected at {0}")]
    CircularInheritance(PathBuf),
    #[error("unsupported profile schema version {0}")]
    UnsupportedSchemaVersion(u32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeadzoneShape {
    Radial,
    Axial,
    Square,
}

impl Default for DeadzoneShape {
    fn default() -> Self {
        Self::Radial
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DeadzoneConfig {
    pub shape: DeadzoneShape,
    pub inner: f32,
    pub outer: f32,
    pub anti_deadzone: f32,
    pub outer_ring_threshold: f32,
}

impl Default for DeadzoneConfig {
    fn default() -> Self {
        Self {
            shape: DeadzoneShape::Radial,
            inner: 0.15,
            outer: 0.98,
            anti_deadzone: 0.0,
            outer_ring_threshold: 0.90,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct CurveNode {
    pub x: f32,
    pub y: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SplineCurve {
    pub nodes: Vec<CurveNode>,
}

impl Default for SplineCurve {
    fn default() -> Self {
        Self {
            nodes: vec![
                CurveNode { x: 0.0, y: 0.0 },
                CurveNode { x: 0.35, y: 0.25 },
                CurveNode { x: 0.70, y: 0.65 },
                CurveNode { x: 1.0, y: 1.0 },
            ],
        }
    }
}

impl SplineCurve {
    /// Evaluates the multi-node curve with clamped monotonic Hermite / piecewise interpolation.
    pub fn evaluate(&self, input: f32) -> f32 {
        let sign = input.signum();
        let x = input.abs().clamp(0.0, 1.0);
        if self.nodes.is_empty() {
            return input;
        }
        if self.nodes.len() == 1 {
            return sign * self.nodes[0].y.clamp(0.0, 1.0);
        }

        let mut sorted = self.nodes.clone();
        sorted.sort_by(|a, b| a.x.total_cmp(&b.x));

        if x <= sorted[0].x {
            return sign * sorted[0].y.clamp(0.0, 1.0);
        }
        if x >= sorted[sorted.len() - 1].x {
            return sign * sorted[sorted.len() - 1].y.clamp(0.0, 1.0);
        }

        for i in 0..(sorted.len() - 1) {
            let p0 = sorted[i];
            let p1 = sorted[i + 1];
            if x >= p0.x && x <= p1.x {
                let span = (p1.x - p0.x).max(1e-5);
                let t = ((x - p0.x) / span).clamp(0.0, 1.0);
                // Smoothstep cubic interpolation between nodes for smooth feel
                let smooth = t * t * (3.0 - 2.0 * t);
                let y = p0.y + (p1.y - p0.y) * smooth;
                return sign * y.clamp(0.0, 1.0);
            }
        }
        input
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MouseRegionConfig {
    pub enabled: bool,
    pub center_x: f32,
    pub center_y: f32,
    pub radius_x: f32,
    pub radius_y: f32,
    pub snap_on_enter: bool,
}

impl Default for MouseRegionConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            center_x: 0.5,
            center_y: 0.5,
            radius_x: 0.25,
            radius_y: 0.25,
            snap_on_enter: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GyroConfig {
    pub enabled: bool,
    pub sensitivity: f32,
    pub activation_button: Option<Button>,
    pub invert_y: bool,
}

impl Default for GyroConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            sensitivity: 1.5,
            activation_button: Some(Button::L2),
            invert_y: false,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TouchpadMode {
    Disabled,
    Cursor,
    Scroll,
    DpadRegions,
}

impl Default for TouchpadMode {
    fn default() -> Self {
        Self::Cursor
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TouchpadConfig {
    pub mode: TouchpadMode,
    pub sensitivity: f32,
}

impl Default for TouchpadConfig {
    fn default() -> Self {
        Self {
            mode: TouchpadMode::Cursor,
            sensitivity: 2.0,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PressMode {
    Tap,
    DoubleTap,
    LongPress,
    Release,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ProfileAction {
    Noop,
    ToggleMouseMode,
    ActivateLayer {
        layer: String,
    },
    DeactivateLayer {
        layer: String,
    },
    Notify {
        message: String,
    },
    /// Zero-trust gated: disabled until user approves SHA-256 hash.
    ShellExec {
        program: String,
        args: Vec<String>,
        sha256: Option<String>,
    },
    /// Zero-trust gated: disabled until user approves SHA-256 hash.
    Webhook {
        url: String,
        method: String,
        body: Option<String>,
        sha256: Option<String>,
    },
    /// Zero-trust gated: runs in zero-I/O Rhai sandbox with max_operations limit.
    RhaiScript {
        script_path: Option<String>,
        inline_script: Option<String>,
        sha256: Option<String>,
    },
}

impl ProfileAction {
    pub fn requires_trust_approval(&self) -> bool {
        matches!(
            self,
            Self::ShellExec { .. } | Self::Webhook { .. } | Self::RhaiScript { .. }
        )
    }

    /// Computes canonical SHA-256 digest of the privileged action definition.
    pub fn canonical_sha256(&self) -> Option<String> {
        match self {
            Self::ShellExec { program, args, .. } => {
                let canonical = format!("shell:{program}:{}", args.join("\u{001f}"));
                Some(sha256_hex(canonical.as_bytes()))
            }
            Self::Webhook {
                url, method, body, ..
            } => {
                let canonical = format!(
                    "webhook:{method}:{url}:{}",
                    body.as_deref().unwrap_or_default()
                );
                Some(sha256_hex(canonical.as_bytes()))
            }
            Self::RhaiScript {
                script_path,
                inline_script,
                ..
            } => {
                let canonical = format!(
                    "rhai:{}:{}",
                    script_path.as_deref().unwrap_or_default(),
                    inline_script.as_deref().unwrap_or_default()
                );
                Some(sha256_hex(canonical.as_bytes()))
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ButtonBinding {
    pub button: Button,
    pub mode: PressMode,
    pub action: ProfileAction,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ChordBinding {
    pub buttons: Vec<Button>,
    pub action: ProfileAction,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DualStageTrigger {
    pub trigger: TriggerSide,
    pub soft_threshold: f32,
    pub full_threshold: f32,
    pub soft_action: ProfileAction,
    pub full_action: ProfileAction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TriggerSide {
    Left,
    Right,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ConditionRule {
    ForegroundProcessContains { value: String },
    ForegroundTitleContains { value: String },
    LayerActive { layer: String },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ActionLayer {
    pub name: String,
    pub priority: i32,
    pub enabled: bool,
    pub conditions: Vec<ConditionRule>,
    pub bindings: Vec<ButtonBinding>,
    pub chords: Vec<ChordBinding>,
    pub dual_stage_triggers: Vec<DualStageTrigger>,
    pub outer_ring_action: Option<ProfileAction>,
}

impl Default for ActionLayer {
    fn default() -> Self {
        Self {
            name: "base".to_string(),
            priority: 0,
            enabled: true,
            conditions: Vec::new(),
            bindings: Vec::new(),
            chords: Vec::new(),
            dual_stage_triggers: Vec::new(),
            outer_ring_action: None,
        }
    }
}

/// Composable profile document supporting `extends` and `includes` mixin inheritance.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ProfileDocument {
    pub schema_version: u32,
    pub name: String,
    pub extends: Option<String>,
    pub includes: Vec<String>,
    pub deadzone: DeadzoneConfig,
    pub stick_curve: SplineCurve,
    pub mouse_region: MouseRegionConfig,
    pub gyro: GyroConfig,
    pub touchpad: TouchpadConfig,
    pub layers: Vec<ActionLayer>,
    pub trusted_hashes: BTreeMap<String, String>,
}

impl Default for ProfileDocument {
    fn default() -> Self {
        Self {
            schema_version: PROFILE_SCHEMA_VERSION,
            name: "Default".to_string(),
            extends: None,
            includes: Vec::new(),
            deadzone: DeadzoneConfig::default(),
            stick_curve: SplineCurve::default(),
            mouse_region: MouseRegionConfig::default(),
            gyro: GyroConfig::default(),
            touchpad: TouchpadConfig::default(),
            layers: vec![ActionLayer::default()],
            trusted_hashes: BTreeMap::new(),
        }
    }
}

impl ProfileDocument {
    pub fn load_with_mixins(path: &Path) -> Result<Self, ProfileError> {
        let mut visiting = HashSet::new();
        Self::load_recursive(path, &mut visiting)
    }

    fn load_recursive(
        path: &Path,
        visiting: &mut HashSet<PathBuf>,
    ) -> Result<Self, ProfileError> {
        let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if !visiting.insert(canonical.clone()) {
            return Err(ProfileError::CircularInheritance(canonical));
        }

        let raw = fs::read_to_string(path).map_err(|source| ProfileError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let child: ProfileDocument = serde_json::from_str(&raw).map_err(|source| {
            ProfileError::Json {
                path: path.to_path_buf(),
                source,
            }
        })?;

        if child.schema_version > PROFILE_SCHEMA_VERSION {
            return Err(ProfileError::UnsupportedSchemaVersion(child.schema_version));
        }

        let base_dir = path.parent().unwrap_or_else(|| Path::new("."));
        let mut resolved = if let Some(parent_rel) = &child.extends {
            Self::load_recursive(&base_dir.join(parent_rel), visiting)?
        } else {
            ProfileDocument::default()
        };

        for inc_rel in &child.includes {
            let mixin = Self::load_recursive(&base_dir.join(inc_rel), visiting)?;
            resolved.merge_from(mixin);
        }

        resolved.merge_from(child);
        resolved.extends = None;
        resolved.includes.clear();

        visiting.remove(&canonical);
        Ok(resolved)
    }

    /// Applies `overlay` onto `self` (additive layers merged by name; hashes merged).
    pub fn merge_from(&mut self, overlay: Self) {
        self.name = overlay.name;
        self.deadzone = overlay.deadzone;
        self.stick_curve = overlay.stick_curve;
        self.mouse_region = overlay.mouse_region;
        self.gyro = overlay.gyro;
        self.touchpad = overlay.touchpad;

        for layer in overlay.layers {
            if let Some(existing) = self.layers.iter_mut().find(|l| l.name == layer.name) {
                existing.priority = layer.priority;
                existing.enabled = layer.enabled;
                existing.conditions.extend(layer.conditions);
                existing.bindings.extend(layer.bindings);
                existing.chords.extend(layer.chords);
                existing
                    .dual_stage_triggers
                    .extend(layer.dual_stage_triggers);
                if layer.outer_ring_action.is_some() {
                    existing.outer_ring_action = layer.outer_ring_action;
                }
            } else {
                self.layers.push(layer);
            }
        }
        self.layers.sort_by_key(|l| l.priority);

        for (k, v) in overlay.trusted_hashes {
            self.trusted_hashes.insert(k, v);
        }
    }

    pub fn collect_untrusted_actions(&self) -> Vec<(String, String)> {
        let mut pending = Vec::new();
        for layer in &self.layers {
            for b in &layer.bindings {
                self.check_action(&b.action, &mut pending);
            }
            for c in &layer.chords {
                self.check_action(&c.action, &mut pending);
            }
            for d in &layer.dual_stage_triggers {
                self.check_action(&d.soft_action, &mut pending);
                self.check_action(&d.full_action, &mut pending);
            }
            if let Some(a) = &layer.outer_ring_action {
                self.check_action(a, &mut pending);
            }
        }
        pending
    }

    fn check_action(&self, action: &ProfileAction, out: &mut Vec<(String, String)>) {
        if !action.requires_trust_approval() {
            return;
        }
        if let Some(digest) = action.canonical_sha256() {
            let approved = self
                .trusted_hashes
                .values()
                .any(|h| h.eq_ignore_ascii_case(&digest));
            if !approved {
                out.push((format!("{action:?}"), digest));
            }
        }
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    let digest = hasher.finalize();
    let mut hex = String::with_capacity(digest.len() * 2);
    for b in digest {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}
