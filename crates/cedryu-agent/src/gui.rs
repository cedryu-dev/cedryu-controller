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
use crate::hw_feedback::{HardwareFeedbackHub, RawTriggerEffect};
use crate::i18n::Language;
use crate::input_mapper::{is_binding_valid, FeedbackRequest, InputMapperEngine, LivePadState, MappedCat, MappedRule, MapperConfig, MapperStyle, MapperTriggerEffect, TriggerRule, BTN_COUNT};
use crate::ipc_client;
use crate::tray::{AgentTray, TrayCommand};
use crate::trust::TrustStore;
use crate::window_watch::ForegroundWindow;
use cedryu_common::profile::{CurveNode, DeadzoneShape, ProfileDocument, TouchpadMode};
use cedryu_common::{DaemonStatus, IpcCommand, IpcPayload, IpcRequest, IpcResult, APP_VERSION};
use eframe::egui;
use serde::{Deserialize, Serialize};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UiTab {
    Basic,
    Layout,
    Expert,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum ControllerStyle {
    Xbox,
    PlayStation,
    SwitchPro,
}

impl ControllerStyle {
    fn label(self, lang: Language) -> &'static str {
        match (lang, self) {
            (Language::ZhTw, Self::Xbox) => "Xbox 手把",
            (Language::ZhTw, Self::PlayStation) => "PlayStation (DualSense)",
            (Language::ZhTw, Self::SwitchPro) => "Switch Pro 手把",
            (Language::En, Self::Xbox) => "Xbox",
            (Language::En, Self::PlayStation) => "PlayStation (DualSense)",
            (Language::En, Self::SwitchPro) => "Switch Pro",
        }
    }

    fn to_mapper_style(self) -> MapperStyle {
        match self {
            Self::Xbox => MapperStyle::Xbox,
            Self::PlayStation => MapperStyle::PlayStation,
            Self::SwitchPro => MapperStyle::SwitchPro,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
enum PadButton {
    Lt,
    Lb,
    Rt,
    Rb,
    DpadUp,
    DpadDown,
    DpadLeft,
    DpadRight,
    LStick,
    RStick,
    View,
    Home,
    Menu,
    Touchpad,
    South,
    East,
    West,
    North,
}

impl PadButton {
    const ALL: [PadButton; BTN_COUNT] = [
        Self::Lt,
        Self::Lb,
        Self::Rt,
        Self::Rb,
        Self::DpadUp,
        Self::DpadDown,
        Self::DpadLeft,
        Self::DpadRight,
        Self::LStick,
        Self::RStick,
        Self::View,
        Self::Home,
        Self::Menu,
        Self::Touchpad,
        Self::South,
        Self::East,
        Self::West,
        Self::North,
    ];

    fn as_index(self) -> usize {
        match self {
            Self::Lt => 0,
            Self::Lb => 1,
            Self::Rt => 2,
            Self::Rb => 3,
            Self::DpadUp => 4,
            Self::DpadDown => 5,
            Self::DpadLeft => 6,
            Self::DpadRight => 7,
            Self::LStick => 8,
            Self::RStick => 9,
            Self::View => 10,
            Self::Home => 11,
            Self::Menu => 12,
            Self::Touchpad => 13,
            Self::South => 14,
            Self::East => 15,
            Self::West => 16,
            Self::North => 17,
        }
    }

    fn short_label(self, style: ControllerStyle) -> &'static str {
        match (style, self) {
            (_, Self::DpadUp) => "▲",
            (_, Self::DpadDown) => "▼",
            (_, Self::DpadLeft) => "◀",
            (_, Self::DpadRight) => "▶",
            (ControllerStyle::SwitchPro, Self::Touchpad) => "CAPTURE",
            (_, Self::Touchpad) => "TOUCHPAD",

            (ControllerStyle::Xbox, Self::Lt) => "LT",
            (ControllerStyle::Xbox, Self::Lb) => "LB",
            (ControllerStyle::Xbox, Self::Rt) => "RT",
            (ControllerStyle::Xbox, Self::Rb) => "RB",
            (ControllerStyle::Xbox, Self::LStick) => "LS",
            (ControllerStyle::Xbox, Self::RStick) => "RS",
            (ControllerStyle::Xbox, Self::View) => "View",
            (ControllerStyle::Xbox, Self::Home) => "Home",
            (ControllerStyle::Xbox, Self::Menu) => "Menu",
            (ControllerStyle::Xbox, Self::South) => "A",
            (ControllerStyle::Xbox, Self::East) => "B",
            (ControllerStyle::Xbox, Self::West) => "X",
            (ControllerStyle::Xbox, Self::North) => "Y",

            (ControllerStyle::PlayStation, Self::Lt) => "L2",
            (ControllerStyle::PlayStation, Self::Lb) => "L1",
            (ControllerStyle::PlayStation, Self::Rt) => "R2",
            (ControllerStyle::PlayStation, Self::Rb) => "R1",
            (ControllerStyle::PlayStation, Self::LStick) => "L3",
            (ControllerStyle::PlayStation, Self::RStick) => "R3",
            (ControllerStyle::PlayStation, Self::View) => "Create",
            (ControllerStyle::PlayStation, Self::Home) => "PS",
            (ControllerStyle::PlayStation, Self::Menu) => "Opt",
            (ControllerStyle::PlayStation, Self::South) => "✕",
            (ControllerStyle::PlayStation, Self::East) => "○",
            (ControllerStyle::PlayStation, Self::West) => "□",
            (ControllerStyle::PlayStation, Self::North) => "△",

            (ControllerStyle::SwitchPro, Self::Lt) => "ZL",
            (ControllerStyle::SwitchPro, Self::Lb) => "L",
            (ControllerStyle::SwitchPro, Self::Rt) => "ZR",
            (ControllerStyle::SwitchPro, Self::Rb) => "R",
            (ControllerStyle::SwitchPro, Self::LStick) => "LS",
            (ControllerStyle::SwitchPro, Self::RStick) => "RS",
            (ControllerStyle::SwitchPro, Self::View) => "-",
            (ControllerStyle::SwitchPro, Self::Home) => "Home",
            (ControllerStyle::SwitchPro, Self::Menu) => "+",
            (ControllerStyle::SwitchPro, Self::South) => "B",
            (ControllerStyle::SwitchPro, Self::East) => "A",
            (ControllerStyle::SwitchPro, Self::West) => "Y",
            (ControllerStyle::SwitchPro, Self::North) => "X",
        }
    }

    fn display_name(self, lang: Language, style: ControllerStyle) -> String {
        let code = self.short_label(style);
        match (lang, self) {
            (Language::ZhTw, Self::Lt) => format!("左扳機 ({code})"),
            (Language::ZhTw, Self::Lb) => format!("左肩鍵 ({code})"),
            (Language::ZhTw, Self::Rt) => format!("右扳機 ({code})"),
            (Language::ZhTw, Self::Rb) => format!("右肩鍵 ({code})"),
            (Language::ZhTw, Self::DpadUp) => "十字鍵 上".to_string(),
            (Language::ZhTw, Self::DpadDown) => "十字鍵 下".to_string(),
            (Language::ZhTw, Self::DpadLeft) => "十字鍵 左".to_string(),
            (Language::ZhTw, Self::DpadRight) => "十字鍵 右".to_string(),
            (Language::ZhTw, Self::LStick) => format!("左類比搖桿 ({code})"),
            (Language::ZhTw, Self::RStick) => format!("右類比搖桿 ({code})"),
            (Language::ZhTw, Self::View) => format!("左功能鍵 ({code})"),
            (Language::ZhTw, Self::Home) => format!("主頁鍵 ({code})"),
            (Language::ZhTw, Self::Menu) => format!("右功能鍵 ({code})"),
            (Language::ZhTw, Self::Touchpad) if style == ControllerStyle::SwitchPro => "照相鍵 (Capture)".to_string(),
            (Language::ZhTw, Self::Touchpad) => "中央觸控板 (Touchpad)".to_string(),
            (Language::ZhTw, Self::South) => format!("下方動作鍵 ({code})"),
            (Language::ZhTw, Self::East) => format!("右側動作鍵 ({code})"),
            (Language::ZhTw, Self::West) => format!("左側動作鍵 ({code})"),
            (Language::ZhTw, Self::North) => format!("上方動作鍵 ({code})"),

            (Language::En, Self::Lt) => format!("Left Trigger ({code})"),
            (Language::En, Self::Lb) => format!("Left Bumper ({code})"),
            (Language::En, Self::Rt) => format!("Right Trigger ({code})"),
            (Language::En, Self::Rb) => format!("Right Bumper ({code})"),
            (Language::En, Self::DpadUp) => "D-Pad Up".to_string(),
            (Language::En, Self::DpadDown) => "D-Pad Down".to_string(),
            (Language::En, Self::DpadLeft) => "D-Pad Left".to_string(),
            (Language::En, Self::DpadRight) => "D-Pad Right".to_string(),
            (Language::En, Self::LStick) => format!("Left Stick ({code})"),
            (Language::En, Self::RStick) => format!("Right Stick ({code})"),
            (Language::En, Self::View) => format!("Left System ({code})"),
            (Language::En, Self::Home) => format!("Home / Guide ({code})"),
            (Language::En, Self::Menu) => format!("Right System ({code})"),
            (Language::En, Self::Touchpad) if style == ControllerStyle::SwitchPro => "Capture Button".to_string(),
            (Language::En, Self::Touchpad) => "Center Touchpad".to_string(),
            (Language::En, Self::South) => format!("South Face ({code})"),
            (Language::En, Self::East) => format!("East Face ({code})"),
            (Language::En, Self::West) => format!("West Face ({code})"),
            (Language::En, Self::North) => format!("North Face ({code})"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum AdaptiveUiMode {
    Off,
    Continuous,
    WeaponSection,
    Vibration,
}

impl AdaptiveUiMode {
    fn label(self, lang: Language) -> &'static str {
        match (lang, self) {
            (Language::ZhTw, Self::Off) => "無阻力 (Off)",
            (Language::ZhTw, Self::Continuous) => "連續阻力",
            (Language::ZhTw, Self::WeaponSection) => "段落擊發",
            (Language::ZhTw, Self::Vibration) => "高頻震動",
            (Language::En, Self::Off) => "Off",
            (Language::En, Self::Continuous) => "Continuous",
            (Language::En, Self::WeaponSection) => "Weapon Section",
            (Language::En, Self::Vibration) => "Vibration",
        }
    }

    fn as_raw_code(self) -> u8 {
        match self {
            Self::Off => 0,
            Self::Continuous => 1,
            Self::WeaponSection => 2,
            Self::Vibration => 3,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct TriggerSettings {
    soft_pull_threshold: f32,
    full_pull_threshold: f32,
    hair_trigger: bool,
    full_pull_action: String,
    adaptive_mode: AdaptiveUiMode,
    start_pos: u8,
    end_pos: u8,
    force: u8,
    frequency: u8,
}

impl TriggerSettings {
    fn to_raw_effect(&self) -> RawTriggerEffect {
        RawTriggerEffect {
            mode: self.adaptive_mode.as_raw_code(),
            start_pos: self.start_pos,
            end_pos: self.end_pos,
            force: self.force,
            frequency: self.frequency,
        }
    }

    fn to_mapper_rule(&self) -> TriggerRule {
        TriggerRule {
            soft_pull: self.soft_pull_threshold,
            full_pull: self.full_pull_threshold,
            hair_trigger: self.hair_trigger,
            full_pull_action: self.full_pull_action.clone(),
        }
    }
}

impl Default for TriggerSettings {
    fn default() -> Self {
        Self {
            soft_pull_threshold: 0.30,
            full_pull_threshold: 0.90,
            hair_trigger: false,
            full_pull_action: "Left Click".to_string(),
            adaptive_mode: AdaptiveUiMode::Off,
            start_pos: 40,
            end_pos: 160,
            force: 180,
            frequency: 30,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
enum BindingCategory {
    Gamepad,
    Keyboard,
    Mouse,
    Disabled,
}

impl BindingCategory {
    fn label(self, lang: Language) -> &'static str {
        match (lang, self) {
            (Language::ZhTw, Self::Gamepad) => "虛擬手把",
            (Language::ZhTw, Self::Keyboard) => "鍵盤按鍵",
            (Language::ZhTw, Self::Mouse) => "滑鼠動作",
            (Language::ZhTw, Self::Disabled) => "停用",
            (Language::En, Self::Gamepad) => "Gamepad",
            (Language::En, Self::Keyboard) => "Keyboard",
            (Language::En, Self::Mouse) => "Mouse",
            (Language::En, Self::Disabled) => "Disabled",
        }
    }

    fn to_mapped_cat(self) -> MappedCat {
        match self {
            Self::Gamepad => MappedCat::Gamepad,
            Self::Keyboard => MappedCat::Keyboard,
            Self::Mouse => MappedCat::Mouse,
            Self::Disabled => MappedCat::Disabled,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct VisualBinding {
    category: BindingCategory,
    value: String,
    turbo: bool,
    #[serde(default = "default_turbo_hz")]
    turbo_hz: u8,
    toggle: bool,
}

fn default_turbo_hz() -> u8 {
    15
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct XboxFeedbackProfile {
    grip_left: u8,
    grip_right: u8,
    trigger_left: u8,
    trigger_right: u8,
    guide_led_brightness: u8,
}

impl Default for XboxFeedbackProfile {
    fn default() -> Self {
        Self {
            grip_left: 200,
            grip_right: 150,
            trigger_left: 160,
            trigger_right: 160,
            guide_led_brightness: 80,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PsFeedbackProfile {
    haptic_left: u8,
    haptic_right: u8,
    haptic_gain: f32,
    lightbar_rgb: [u8; 3],
    lightbar_brightness: f32,
    player_led: u8,
}

impl Default for PsFeedbackProfile {
    fn default() -> Self {
        Self {
            haptic_left: 190,
            haptic_right: 145,
            haptic_gain: 1.0,
            lightbar_rgb: [47, 118, 246],
            lightbar_brightness: 1.0,
            player_led: 1,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SwitchFeedbackProfile {
    left_amp: u8,
    left_freq_hz: u16,
    right_amp: u8,
    right_freq_hz: u16,
    home_led_brightness: u8,
    player_led: u8,
}

impl Default for SwitchFeedbackProfile {
    fn default() -> Self {
        Self {
            left_amp: 180,
            left_freq_hz: 160,
            right_amp: 150,
            right_freq_hz: 320,
            home_led_brightness: 85,
            player_led: 1,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum RumbleTestMode {
    Idle,
    LeftOnly,
    RightOnly,
    TriggersOnly,
    Both,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
struct ActiveRumbleState {
    left_grip: u8,
    right_grip: u8,
    left_trigger: u8,
    right_trigger: u8,
    freq_hz: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct VisualProfile {
    name: String,
    controller_style: ControllerStyle,
    bindings: BTreeMap<PadButton, VisualBinding>,
    lt_trigger: TriggerSettings,
    rt_trigger: TriggerSettings,
    #[serde(default)]
    xbox_fb: XboxFeedbackProfile,
    #[serde(default)]
    ps_fb: PsFeedbackProfile,
    #[serde(default)]
    switch_fb: SwitchFeedbackProfile,
}

fn default_desktop_bindings_for(style: ControllerStyle) -> BTreeMap<PadButton, VisualBinding> {
    let mut map = BTreeMap::new();
    let (south_key, east_key) = match style {
        ControllerStyle::SwitchPro => ("Esc", "Enter"),
        ControllerStyle::Xbox | ControllerStyle::PlayStation => ("Enter", "Esc"),
    };
    let entries = [
        (PadButton::Lt, BindingCategory::Mouse, "Right Click"),
        (PadButton::Lb, BindingCategory::Keyboard, "Browser Back"),
        (PadButton::Rt, BindingCategory::Mouse, "Left Click"),
        (PadButton::Rb, BindingCategory::Keyboard, "Browser Forward"),
        (PadButton::DpadUp, BindingCategory::Keyboard, "Up Arrow"),
        (PadButton::DpadDown, BindingCategory::Keyboard, "Down Arrow"),
        (PadButton::DpadLeft, BindingCategory::Keyboard, "Left Arrow"),
        (PadButton::DpadRight, BindingCategory::Keyboard, "Right Arrow"),
        (PadButton::LStick, BindingCategory::Mouse, "Cursor Move"),
        (PadButton::RStick, BindingCategory::Mouse, "Scroll Wheel"),
        (PadButton::View, BindingCategory::Keyboard, "Alt + Tab"),
        (PadButton::Home, BindingCategory::Keyboard, "Win"),
        (PadButton::Menu, BindingCategory::Keyboard, "Esc"),
        (
            PadButton::Touchpad,
            if style == ControllerStyle::SwitchPro {
                BindingCategory::Keyboard
            } else {
                BindingCategory::Mouse
            },
            if style == ControllerStyle::SwitchPro {
                "PrintScreen"
            } else {
                "Cursor Move"
            },
        ),
        (PadButton::South, BindingCategory::Keyboard, south_key),
        (PadButton::East, BindingCategory::Keyboard, east_key),
        (PadButton::West, BindingCategory::Mouse, "Middle Click"),
        (PadButton::North, BindingCategory::Keyboard, "Space"),
    ];
    for (btn, category, val) in entries {
        map.insert(
            btn,
            VisualBinding {
                category,
                value: val.to_string(),
                turbo: false,
                turbo_hz: 15,
                toggle: false,
            },
        );
    }
    map
}

fn default_desktop_bindings() -> BTreeMap<PadButton, VisualBinding> {
    default_desktop_bindings_for(ControllerStyle::Xbox)
}

fn default_fps_bindings() -> BTreeMap<PadButton, VisualBinding> {
    let mut map = BTreeMap::new();
    let entries = [
        (PadButton::Lt, BindingCategory::Mouse, "Right Click"),
        (PadButton::Lb, BindingCategory::Keyboard, "Q"),
        (PadButton::Rt, BindingCategory::Mouse, "Left Click"),
        (PadButton::Rb, BindingCategory::Keyboard, "E"),
        (PadButton::DpadUp, BindingCategory::Keyboard, "1"),
        (PadButton::DpadDown, BindingCategory::Keyboard, "3"),
        (PadButton::DpadLeft, BindingCategory::Keyboard, "4"),
        (PadButton::DpadRight, BindingCategory::Keyboard, "2"),
        (PadButton::LStick, BindingCategory::Keyboard, "WASD"),
        (PadButton::RStick, BindingCategory::Mouse, "Scroll Wheel"),
        (PadButton::View, BindingCategory::Keyboard, "Tab"),
        (PadButton::Home, BindingCategory::Keyboard, "Win"),
        (PadButton::Menu, BindingCategory::Keyboard, "Esc"),
        (PadButton::Touchpad, BindingCategory::Keyboard, "M (Map)"),
        (PadButton::South, BindingCategory::Keyboard, "Space"),
        (PadButton::East, BindingCategory::Keyboard, "Ctrl"),
        (PadButton::West, BindingCategory::Keyboard, "R"),
        (PadButton::North, BindingCategory::Keyboard, "F"),
    ];
    for (btn, category, val) in entries {
        map.insert(
            btn,
            VisualBinding {
                category,
                value: val.to_string(),
                turbo: false,
                turbo_hz: 15,
                toggle: false,
            },
        );
    }
    map
}

fn default_gamepad_passthrough_bindings() -> BTreeMap<PadButton, VisualBinding> {
    let mut map = BTreeMap::new();
    let entries = [
        (PadButton::Lt, BindingCategory::Gamepad, "Xbox LT"),
        (PadButton::Lb, BindingCategory::Gamepad, "Xbox LB"),
        (PadButton::Rt, BindingCategory::Gamepad, "Xbox RT"),
        (PadButton::Rb, BindingCategory::Gamepad, "Xbox RB"),
        (PadButton::DpadUp, BindingCategory::Gamepad, "D-Pad Up"),
        (PadButton::DpadDown, BindingCategory::Gamepad, "D-Pad Down"),
        (PadButton::DpadLeft, BindingCategory::Gamepad, "D-Pad Left"),
        (PadButton::DpadRight, BindingCategory::Gamepad, "D-Pad Right"),
        (PadButton::LStick, BindingCategory::Gamepad, "Left Stick"),
        (PadButton::RStick, BindingCategory::Gamepad, "Right Stick"),
        (PadButton::View, BindingCategory::Gamepad, "View"),
        (PadButton::Home, BindingCategory::Keyboard, "Win"),
        (PadButton::Menu, BindingCategory::Gamepad, "Menu"),
        (PadButton::Touchpad, BindingCategory::Mouse, "Cursor Move"),
        (PadButton::South, BindingCategory::Gamepad, "Xbox A"),
        (PadButton::East, BindingCategory::Gamepad, "Xbox B"),
        (PadButton::West, BindingCategory::Gamepad, "Xbox X"),
        (PadButton::North, BindingCategory::Gamepad, "Xbox Y"),
    ];
    for (btn, category, val) in entries {
        map.insert(
            btn,
            VisualBinding {
                category,
                value: val.to_string(),
                turbo: false,
                turbo_hz: 15,
                toggle: false,
            },
        );
    }
    map
}

fn card_frame() -> egui::Frame {
    egui::Frame::none()
        .fill(egui::Color32::from_rgb(24, 29, 39))
        .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(46, 55, 72)))
        .rounding(egui::Rounding::same(12.0))
        .inner_margin(egui::Margin::same(14.0))
}

fn profiles_dir() -> PathBuf {
    PathBuf::from("profiles")
}

fn sanitize_profile_name(name: &str) -> String {
    let cleaned: String = name
        .trim()
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '_' || *c == '-' || *c == ' ')
        .collect();
    if cleaned.is_empty() {
        "Default".to_string()
    } else {
        cleaned
    }
}

fn list_saved_profiles() -> Vec<String> {
    let mut names = Vec::new();
    if let Ok(entries) = std::fs::read_dir(profiles_dir()) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|s| s.to_str()) == Some("json") {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    names.push(stem.to_string());
                }
            }
        }
    }
    names.sort();
    names
}

fn apply_curve_preset(nodes: &mut [CurveNode], shape: fn(f32) -> f32) {
    let len = nodes.len();
    if len == 0 {
        return;
    }
    for (i, node) in nodes.iter_mut().enumerate() {
        let t = if len == 1 {
            1.0
        } else {
            i as f32 / (len - 1) as f32
        };
        node.x = (t * 100.0).round() / 100.0;
        node.y = (shape(t).clamp(0.0, 1.0) * 100.0).round() / 100.0;
    }
}

pub struct AgentSharedView {
    pub daemon_status: Option<DaemonStatus>,
    pub daemon_error: Option<String>,
    pub foreground: ForegroundWindow,
    pub profile: ProfileDocument,
    pub trust_store: TrustStore,
    pub trust_path: PathBuf,
    pub active_layers: Vec<String>,
    pub last_notification: Option<String>,
}

pub struct CedryuAgentApp {
    shared: Arc<Mutex<AgentSharedView>>,
    active_tab: UiTab,
    controller_style: ControllerStyle,
    language: Language,
    tray: Option<AgentTray>,
    initialized_style: bool,
    selected_button: PadButton,
    bindings: BTreeMap<PadButton, VisualBinding>,
    lt_trigger: TriggerSettings,
    rt_trigger: TriggerSettings,
    listening_for_bind: bool,
    current_profile_name: String,
    new_profile_input: String,
    saved_profiles: Vec<String>,
    profile_status_msg: Option<String>,
    dragged_curve_node: Option<usize>,
    xbox_fb: XboxFeedbackProfile,
    ps_fb: PsFeedbackProfile,
    switch_fb: SwitchFeedbackProfile,
    rumble_test_mode: RumbleTestMode,
    rumble_test_until: Option<Instant>,
    start_instant: Instant,
    // Real Hardware Feedback & Live Input Mapper
    hw: HardwareFeedbackHub,
    detected_devices: Vec<String>,
    hw_status_msg: String,
    hw_status_ok: bool,
    last_rumble_sent: (u8, u8),
    mapper: InputMapperEngine,
    mapping_enabled: bool,
    cursor_speed: f32,
    scroll_speed: f32,
    live_pad: LivePadState,
}

impl CedryuAgentApp {
    pub fn new(
        shared: Arc<Mutex<AgentSharedView>>,
        tray: Option<AgentTray>,
        language: Language,
    ) -> Self {
        let saved_profiles = list_saved_profiles();
        let mut hw = HardwareFeedbackHub::new();
        let detected_devices = hw.scan_connected();
        let hw_status_msg = if detected_devices.is_empty() {
            if language == Language::ZhTw {
                "尚未偵測到實體手把（請插上 USB 或連線藍牙後點「重新掃描實體手把」）".to_string()
            } else {
                "No physical controller detected (connect via USB/Bluetooth and click Rescan Hardware)".to_string()
            }
        } else if language == Language::ZhTw {
            format!("已連線實體裝置：{}", detected_devices.join(" / "))
        } else {
            format!("Connected hardware: {}", detected_devices.join(" / "))
        };
        let hw_status_ok = !detected_devices.is_empty();

        // Auto-select controller style based on detected hardware
        let initial_style = if detected_devices.iter().any(|d| d.contains("DualSense")) {
            ControllerStyle::PlayStation
        } else if detected_devices.iter().any(|d| d.contains("Switch Pro")) {
            ControllerStyle::SwitchPro
        } else {
            ControllerStyle::Xbox
        };

        let mapper = InputMapperEngine::start(MapperConfig::default());

        let mut app = Self {
            shared,
            active_tab: UiTab::Layout,
            controller_style: initial_style,
            language,
            tray,
            initialized_style: false,
            selected_button: PadButton::South,
            bindings: default_desktop_bindings_for(initial_style),
            lt_trigger: TriggerSettings::default(),
            rt_trigger: TriggerSettings::default(),
            listening_for_bind: false,
            current_profile_name: "Default".to_string(),
            new_profile_input: String::new(),
            saved_profiles,
            profile_status_msg: None,
            dragged_curve_node: None,
            xbox_fb: XboxFeedbackProfile::default(),
            ps_fb: PsFeedbackProfile::default(),
            switch_fb: SwitchFeedbackProfile::default(),
            rumble_test_mode: RumbleTestMode::Idle,
            rumble_test_until: None,
            start_instant: Instant::now(),
            hw,
            detected_devices,
            hw_status_msg,
            hw_status_ok,
            last_rumble_sent: (0, 0),
            mapper,
            mapping_enabled: true,
            cursor_speed: 14.0,
            scroll_speed: 1.0,
            live_pad: LivePadState::default(),
        };
        if let Some(first) = app.saved_profiles.first().cloned() {
            app.load_visual_profile(&first);
        }
        app.sync_mapper_config();
        app
    }

    fn sync_mapper_config(&self) {
        let deadzone = self
            .shared
            .lock()
            .map(|s| s.profile.deadzone.inner.clamp(0.02, 0.5))
            .unwrap_or(0.14);

        let mut rules = Vec::with_capacity(BTN_COUNT);
        for btn in PadButton::ALL {
            if let Some(b) = self.bindings.get(&btn) {
                rules.push(MappedRule {
                    category: b.category.to_mapped_cat(),
                    value: b.value.clone(),
                    turbo: b.turbo,
                    turbo_hz: b.turbo_hz,
                    toggle: b.toggle,
                });
            } else {
                rules.push(MappedRule::default());
            }
        }

        self.mapper.update_config(MapperConfig {
            enabled: self.mapping_enabled && !self.listening_for_bind,
            style: self.controller_style.to_mapper_style(),
            deadzone,
            cursor_speed: self.cursor_speed,
            scroll_speed: self.scroll_speed,
            rules,
            lt_rule: self.lt_trigger.to_mapper_rule(),
            rt_rule: self.rt_trigger.to_mapper_rule(),
        });
    }

    fn effective_ps_lightbar_rgb(&self) -> [u8; 3] {
        let b = self.ps_fb.lightbar_brightness.clamp(0.0, 1.0);
        [
            (self.ps_fb.lightbar_rgb[0] as f32 * b).round() as u8,
            (self.ps_fb.lightbar_rgb[1] as f32 * b).round() as u8,
            (self.ps_fb.lightbar_rgb[2] as f32 * b).round() as u8,
        ]
    }

    fn apply_hardware_feedback(&mut self, left_rumble: u8, right_rumble: u8, update_leds: bool) {
        let to_eff = |t: &TriggerSettings| MapperTriggerEffect {
            mode: t.adaptive_mode.as_raw_code(),
            start_pos: t.start_pos,
            end_pos: t.end_pos,
            force: t.force,
            frequency: t.frequency,
        };
        let req = FeedbackRequest {
            style: self.controller_style.to_mapper_style(),
            left_rumble,
            right_rumble,
            ps_rgb: self.effective_ps_lightbar_rgb(),
            ps_player_led: self.ps_fb.player_led,
            ps_lt: to_eff(&self.lt_trigger),
            ps_rt: to_eff(&self.rt_trigger),
            sw_left_freq: self.switch_fb.left_freq_hz,
            sw_right_freq: self.switch_fb.right_freq_hz,
            sw_home_led: self.switch_fb.home_led_brightness,
            sw_player_led: self.switch_fb.player_led,
            update_leds,
        };
        self.mapper.set_feedback(req);
        self.last_rumble_sent = (left_rumble, right_rumble);
        let lang = self.language;
        if self.live_pad.connected {
            self.hw_status_ok = true;
            self.hw_status_msg = if left_rumble > 0 || right_rumble > 0 {
                if lang == Language::ZhTw {
                    format!(
                        "已透過統一通道發送 {} 實體震動 (L:{} / R:{})",
                        self.live_pad.source_name, left_rumble, right_rumble
                    )
                } else {
                    format!(
                        "Sent {} rumble via unified channel (L:{} / R:{})",
                        self.live_pad.source_name, left_rumble, right_rumble
                    )
                }
            } else if update_leds {
                if lang == Language::ZhTw {
                    format!("已透過統一通道更新 {} 燈效與扳機設定", self.live_pad.source_name)
                } else {
                    format!("Updated {} LEDs & triggers via unified channel", self.live_pad.source_name)
                }
            } else if lang == Language::ZhTw {
                format!("已停止 {} 震動", self.live_pad.source_name)
            } else {
                format!("Stopped {} rumble", self.live_pad.source_name)
            };
        } else {
            self.hw_status_ok = false;
            self.hw_status_msg = if lang == Language::ZhTw {
                "尚未連線實體手把（請確認上方已顯示輸入源）".to_string()
            } else {
                "No physical controller connected (check Source status above)".to_string()
            };
        }
    }

    fn active_rumble_state(&mut self) -> ActiveRumbleState {
        if let Some(until) = self.rumble_test_until {
            if Instant::now() < until {
                return match self.controller_style {
                    ControllerStyle::Xbox => match self.rumble_test_mode {
                        RumbleTestMode::Idle => ActiveRumbleState::default(),
                        RumbleTestMode::LeftOnly => ActiveRumbleState {
                            left_grip: self.xbox_fb.grip_left,
                            freq_hz: 40.0,
                            ..Default::default()
                        },
                        RumbleTestMode::RightOnly => ActiveRumbleState {
                            right_grip: self.xbox_fb.grip_right,
                            freq_hz: 70.0,
                            ..Default::default()
                        },
                        RumbleTestMode::TriggersOnly => ActiveRumbleState {
                            left_trigger: self.xbox_fb.trigger_left,
                            right_trigger: self.xbox_fb.trigger_right,
                            freq_hz: 85.0,
                            ..Default::default()
                        },
                        RumbleTestMode::Both => ActiveRumbleState {
                            left_grip: self.xbox_fb.grip_left,
                            right_grip: self.xbox_fb.grip_right,
                            left_trigger: self.xbox_fb.trigger_left,
                            right_trigger: self.xbox_fb.trigger_right,
                            freq_hz: 58.0,
                        },
                    },
                    ControllerStyle::PlayStation => {
                        let g = self.ps_fb.haptic_gain.clamp(0.0, 1.5);
                        let l = (self.ps_fb.haptic_left as f32 * g).clamp(0.0, 255.0) as u8;
                        let r = (self.ps_fb.haptic_right as f32 * g).clamp(0.0, 255.0) as u8;
                        match self.rumble_test_mode {
                            RumbleTestMode::Idle | RumbleTestMode::TriggersOnly => {
                                ActiveRumbleState::default()
                            }
                            RumbleTestMode::LeftOnly => ActiveRumbleState {
                                left_grip: l,
                                freq_hz: 45.0,
                                ..Default::default()
                            },
                            RumbleTestMode::RightOnly => ActiveRumbleState {
                                right_grip: r,
                                freq_hz: 78.0,
                                ..Default::default()
                            },
                            RumbleTestMode::Both => ActiveRumbleState {
                                left_grip: l,
                                right_grip: r,
                                freq_hz: 62.0,
                                ..Default::default()
                            },
                        }
                    }
                    ControllerStyle::SwitchPro => match self.rumble_test_mode {
                        RumbleTestMode::Idle | RumbleTestMode::TriggersOnly => {
                            ActiveRumbleState::default()
                        }
                        RumbleTestMode::LeftOnly => ActiveRumbleState {
                            left_grip: self.switch_fb.left_amp,
                            freq_hz: (self.switch_fb.left_freq_hz as f32 / 8.0).clamp(30.0, 120.0),
                            ..Default::default()
                        },
                        RumbleTestMode::RightOnly => ActiveRumbleState {
                            right_grip: self.switch_fb.right_amp,
                            freq_hz: (self.switch_fb.right_freq_hz as f32 / 8.0).clamp(30.0, 120.0),
                            ..Default::default()
                        },
                        RumbleTestMode::Both => ActiveRumbleState {
                            left_grip: self.switch_fb.left_amp,
                            right_grip: self.switch_fb.right_amp,
                            freq_hz: (((self.switch_fb.left_freq_hz + self.switch_fb.right_freq_hz)
                                as f32)
                                / 16.0)
                                .clamp(30.0, 120.0),
                            ..Default::default()
                        },
                    },
                };
            } else {
                self.rumble_test_until = None;
                self.rumble_test_mode = RumbleTestMode::Idle;
                if self.last_rumble_sent != (0, 0) {
                    self.apply_hardware_feedback(0, 0, false);
                }
            }
        }
        ActiveRumbleState::default()
    }

    fn trigger_rumble_test(&mut self, mode: RumbleTestMode, duration_ms: u64) {
        self.rumble_test_mode = mode;
        self.rumble_test_until = Some(Instant::now() + Duration::from_millis(duration_ms));
        let st = self.active_rumble_state();
        self.apply_hardware_feedback(st.left_grip, st.right_grip, false);
    }

    fn stop_rumble_test(&mut self) {
        self.rumble_test_until = None;
        self.rumble_test_mode = RumbleTestMode::Idle;
        self.apply_hardware_feedback(0, 0, false);
    }

    fn save_visual_profile(&mut self, name: &str) {
        let safe_name = sanitize_profile_name(name);
        let dir = profiles_dir();
        if let Err(e) = std::fs::create_dir_all(&dir) {
            self.profile_status_msg = Some(format!("建立資料夾失敗: {e}"));
            return;
        }
        let vp = VisualProfile {
            name: safe_name.clone(),
            controller_style: self.controller_style,
            bindings: self.bindings.clone(),
            lt_trigger: self.lt_trigger.clone(),
            rt_trigger: self.rt_trigger.clone(),
            xbox_fb: self.xbox_fb.clone(),
            ps_fb: self.ps_fb.clone(),
            switch_fb: self.switch_fb.clone(),
        };
        let path = dir.join(format!("{safe_name}.json"));
        match serde_json::to_string_pretty(&vp) {
            Ok(json) => match std::fs::write(&path, json) {
                Ok(_) => {
                    self.current_profile_name = safe_name.clone();
                    self.saved_profiles = list_saved_profiles();
                    self.profile_status_msg = Some(if self.language == Language::ZhTw {
                        format!("已儲存：profiles/{safe_name}.json")
                    } else {
                        format!("Saved: profiles/{safe_name}.json")
                    });
                }
                Err(e) => {
                    self.profile_status_msg = Some(format!("寫入失敗: {e}"));
                }
            },
            Err(e) => {
                self.profile_status_msg = Some(format!("序列化失敗: {e}"));
            }
        }
    }

    fn load_visual_profile(&mut self, name: &str) {
        let path = profiles_dir().join(format!("{name}.json"));
        if let Ok(content) = std::fs::read_to_string(&path) {
            if let Ok(vp) = serde_json::from_str::<VisualProfile>(&content) {
                self.current_profile_name = vp.name;
                self.controller_style = vp.controller_style;
                self.bindings = vp.bindings;
                self.lt_trigger = vp.lt_trigger;
                self.rt_trigger = vp.rt_trigger;
                self.xbox_fb = vp.xbox_fb;
                self.ps_fb = vp.ps_fb;
                self.switch_fb = vp.switch_fb;
                self.profile_status_msg = Some(if self.language == Language::ZhTw {
                    format!("已載入：{name}")
                } else {
                    format!("Loaded: {name}")
                });
                self.sync_mapper_config();
            }
        }
    }

    fn poll_press_to_bind(&mut self, ctx: &egui::Context) {
        if !self.listening_for_bind {
            return;
        }
        let mut captured: Option<(BindingCategory, String)> = None;
        let mut cancelled = false;

        ctx.input(|i| {
            for ev in &i.events {
                match ev {
                    egui::Event::Key {
                        key,
                        pressed: true,
                        modifiers,
                        ..
                    } => {
                        if *key == egui::Key::Escape {
                            cancelled = true;
                            break;
                        }
                        let mut parts = Vec::new();
                        if modifiers.ctrl {
                            parts.push("Ctrl".to_string());
                        }
                        if modifiers.alt {
                            parts.push("Alt".to_string());
                        }
                        if modifiers.shift {
                            parts.push("Shift".to_string());
                        }
                        parts.push(key.name().to_string());
                        captured = Some((BindingCategory::Keyboard, parts.join(" + ")));
                        break;
                    }
                    egui::Event::PointerButton { .. } => {}
                    _ => {}
                }
            }
        });

        if cancelled {
            self.listening_for_bind = false;
            self.sync_mapper_config();
        } else if let Some((cat, val)) = captured {
            let entry = self
                .bindings
                .entry(self.selected_button)
                .or_insert_with(|| VisualBinding {
                    category: cat,
                    value: String::new(),
                    turbo: false,
                    turbo_hz: 15,
                    toggle: false,
                });
            entry.category = cat;
            entry.value = val;
            self.listening_for_bind = false;
            self.sync_mapper_config();
        }
    }

    fn init_visuals_and_fonts(&mut self, ctx: &egui::Context) {
        if self.initialized_style {
            return;
        }
        self.initialized_style = true;

        let candidate_paths = [
            r"C:\Windows\Fonts\msjh.ttc",
            r"C:\Windows\Fonts\msyh.ttc",
            r"C:\Windows\Fonts\kaiu.ttf",
            "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
            "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
        ];
        for path in candidate_paths {
            if let Ok(bytes) = std::fs::read(path) {
                let mut fonts = egui::FontDefinitions::default();
                fonts
                    .font_data
                    .insert("cjk_system".to_owned(), egui::FontData::from_owned(bytes));
                fonts
                    .families
                    .entry(egui::FontFamily::Proportional)
                    .or_default()
                    .push("cjk_system".to_owned());
                fonts
                    .families
                    .entry(egui::FontFamily::Monospace)
                    .or_default()
                    .push("cjk_system".to_owned());
                ctx.set_fonts(fonts);
                break;
            }
        }

        let mut style = (*ctx.style()).clone();
        style.text_styles.insert(
            egui::TextStyle::Heading,
            egui::FontId::new(19.0, egui::FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Body,
            egui::FontId::new(14.5, egui::FontFamily::Proportional),
        );
        style.text_styles.insert(
            egui::TextStyle::Button,
            egui::FontId::new(14.0, egui::FontFamily::Proportional),
        );
        style.spacing.item_spacing = egui::vec2(8.0, 8.0);
        style.spacing.button_padding = egui::vec2(10.0, 5.0);

        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = egui::Color32::from_rgb(16, 20, 28);
        visuals.window_fill = egui::Color32::from_rgb(20, 24, 34);
        visuals.extreme_bg_color = egui::Color32::from_rgb(12, 15, 22);
        visuals.selection.bg_fill = egui::Color32::from_rgb(47, 118, 246);
        visuals.selection.stroke = egui::Stroke::new(1.0_f32, egui::Color32::WHITE);
        visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(33, 40, 54);
        visuals.widgets.inactive.rounding = egui::Rounding::same(7.0);
        visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(45, 55, 74);
        visuals.widgets.hovered.rounding = egui::Rounding::same(7.0);
        visuals.widgets.active.bg_fill = egui::Color32::from_rgb(47, 118, 246);
        visuals.widgets.active.rounding = egui::Rounding::same(7.0);
        style.visuals = visuals;

        ctx.set_style(style);
    }

    fn set_language(&mut self, language: Language) {
        if self.language != language {
            self.language = language;
            if let Some(tray) = &self.tray {
                tray.set_language(language);
            }
            if self.detected_devices.is_empty() && !self.live_pad.connected {
                self.hw_status_msg = if language == Language::ZhTw {
                    "尚未偵測到實體手把（請插上 USB 或連線藍牙後點「重新掃描實體手把」）".to_string()
                } else {
                    "No physical controller detected (connect via USB/Bluetooth and click Rescan Hardware)".to_string()
                };
            } else if !self.detected_devices.is_empty() {
                self.hw_status_msg = if language == Language::ZhTw {
                    format!("已連線實體裝置：{}", self.detected_devices.join(" / "))
                } else {
                    format!("Connected hardware: {}", self.detected_devices.join(" / "))
                };
            }
        }
    }

    fn short_action_tag(&self, btn: PadButton) -> String {
        match self.bindings.get(&btn) {
            Some(b) if b.category != BindingCategory::Disabled => {
                let s = b.value.trim();
                match s {
                    "Left Click" => "L-Click".to_string(),
                    "Right Click" => "R-Click".to_string(),
                    "Middle Click" => "M-Click".to_string(),
                    "Cursor Move" => "Cursor".to_string(),
                    "Scroll Wheel" => "Scroll".to_string(),
                    "Browser Back" => "Back".to_string(),
                    "Browser Forward" => "Fwd".to_string(),
                    "Win" => "Rescue".to_string(),
                    "Up Arrow" => "Up".to_string(),
                    "Down Arrow" => "Down".to_string(),
                    "Left Arrow" => "Left".to_string(),
                    "Right Arrow" => "Right".to_string(),
                    "Backspace" => "Bksp".to_string(),
                    other if other.chars().count() > 8 => {
                        other.chars().take(7).collect::<String>() + "…"
                    }
                    other => other.to_string(),
                }
            }
            _ => "OFF".to_string(),
        }
    }

    fn binding_summary(&self, btn: PadButton, lang: Language) -> String {
        match self.bindings.get(&btn) {
            Some(b) if b.category != BindingCategory::Disabled => {
                format!("{} · {}", b.category.label(lang), b.value)
            }
            _ => {
                if lang == Language::ZhTw {
                    "已停用".to_string()
                } else {
                    "Disabled".to_string()
                }
            }
        }
    }

    fn draw_interactive_stick_curve(
        ui: &mut egui::Ui,
        lang: Language,
        dragged_node: &mut Option<usize>,
        inner_dz: f32,
        anti_dz: f32,
        outer_ring: f32,
        nodes: &mut [CurveNode],
    ) {
        let side = ui.available_width().clamp(240.0, 320.0);
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::click_and_drag());
        let painter = ui.painter_at(rect);

        painter.rect_filled(
            rect,
            egui::Rounding::same(10.0),
            egui::Color32::from_rgb(13, 17, 25),
        );
        painter.rect_stroke(
            rect,
            egui::Rounding::same(10.0),
            egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(45, 55, 72)),
        );

        let pad_l = 28.0_f32;
        let pad_r = 16.0_f32;
        let pad_t = 22.0_f32;
        let pad_b = 26.0_f32;
        let plot = egui::Rect::from_min_max(
            egui::pos2(rect.left() + pad_l, rect.top() + pad_t),
            egui::pos2(rect.right() - pad_r, rect.bottom() - pad_b),
        );

        let to_screen = |nx: f32, ny: f32| -> egui::Pos2 {
            egui::pos2(
                plot.left() + nx.clamp(0.0, 1.0) * plot.width(),
                plot.bottom() - ny.clamp(0.0, 1.0) * plot.height(),
            )
        };

        let span = (outer_ring - inner_dz).max(0.01);
        let node_to_screen = |n: &CurveNode| -> egui::Pos2 {
            let px = (inner_dz + n.x * span).clamp(inner_dz, 1.0);
            let py = if n.y <= 0.001 {
                0.0
            } else {
                (anti_dz + n.y * (1.0 - anti_dz)).clamp(0.0, 1.0)
            };
            to_screen(px, py)
        };

        if response.drag_started() {
            if let Some(pos) = response.interact_pointer_pos() {
                let mut best: Option<(usize, f32)> = None;
                for (idx, n) in nodes.iter().enumerate() {
                    let dist = node_to_screen(n).distance(pos);
                    if dist <= 15.0 && best.map_or(true, |(_, d)| dist < d) {
                        best = Some((idx, dist));
                    }
                }
                *dragged_node = best.map(|(i, _)| i);
            }
        }
        if response.dragged() {
            if let (Some(idx), Some(pos)) = (*dragged_node, response.interact_pointer_pos()) {
                if idx < nodes.len() {
                    let min_x = if idx == 0 {
                        0.0
                    } else {
                        (nodes[idx - 1].x + 0.02).min(0.98)
                    };
                    let max_x = if idx + 1 >= nodes.len() {
                        1.0
                    } else {
                        (nodes[idx + 1].x - 0.02).max(min_x)
                    };
                    let px = ((pos.x - plot.left()) / plot.width()).clamp(inner_dz, outer_ring);
                    let py = ((plot.bottom() - pos.y) / plot.height()).clamp(0.0, 1.0);
                    let nx = ((px - inner_dz) / span).clamp(min_x, max_x);
                    let ny = if py <= anti_dz {
                        0.0
                    } else {
                        ((py - anti_dz) / (1.0 - anti_dz).max(0.01)).clamp(0.0, 1.0)
                    };
                    nodes[idx].x = (nx * 100.0).round() / 100.0;
                    nodes[idx].y = (ny * 100.0).round() / 100.0;
                }
            }
        }
        if response.drag_stopped() {
            *dragged_node = None;
        }

        if inner_dz > 0.0 {
            let dz_rect = egui::Rect::from_min_max(
                egui::pos2(plot.left(), plot.top()),
                egui::pos2(plot.left() + inner_dz.clamp(0.0, 1.0) * plot.width(), plot.bottom()),
            );
            painter.rect_filled(
                dz_rect,
                egui::Rounding::ZERO,
                egui::Color32::from_rgba_unmultiplied(235, 85, 85, 42),
            );
        }

        if outer_ring < 1.0 {
            let out_rect = egui::Rect::from_min_max(
                egui::pos2(plot.left() + outer_ring.clamp(0.0, 1.0) * plot.width(), plot.top()),
                egui::pos2(plot.right(), plot.bottom()),
            );
            painter.rect_filled(
                out_rect,
                egui::Rounding::ZERO,
                egui::Color32::from_rgba_unmultiplied(80, 210, 135, 34),
            );
        }

        let grid_stroke = egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(28, 35, 48));
        for step in 0..=4 {
            let t = step as f32 * 0.25;
            painter.line_segment([to_screen(t, 0.0), to_screen(t, 1.0)], grid_stroke);
            painter.line_segment([to_screen(0.0, t), to_screen(1.0, t)], grid_stroke);
        }

        painter.line_segment(
            [to_screen(0.0, 0.0), to_screen(1.0, 1.0)],
            egui::Stroke::new(1.0_f32, egui::Color32::from_rgba_unmultiplied(150, 165, 190, 70)),
        );

        let mut pts = Vec::with_capacity(nodes.len() + 4);
        pts.push(to_screen(0.0, 0.0));
        pts.push(to_screen(inner_dz, 0.0));
        for n in nodes.iter() {
            pts.push(node_to_screen(n));
        }
        if outer_ring < 1.0 {
            pts.push(to_screen(outer_ring, 1.0));
            pts.push(to_screen(1.0, 1.0));
        }

        let fill_col = egui::Color32::from_rgba_unmultiplied(47, 118, 246, 38);
        for seg in pts.windows(2) {
            let p0 = seg[0];
            let p1 = seg[1];
            if (p1.x - p0.x).abs() > 0.5 {
                let quad = vec![
                    p0,
                    p1,
                    egui::pos2(p1.x, plot.bottom()),
                    egui::pos2(p0.x, plot.bottom()),
                ];
                painter.add(egui::Shape::convex_polygon(quad, fill_col, egui::Stroke::NONE));
            }
        }

        painter.add(egui::Shape::line(
            pts,
            egui::Stroke::new(2.5_f32, egui::Color32::from_rgb(76, 165, 255)),
        ));

        let hover_pos = response.hover_pos();
        let mut active_tooltip: Option<(egui::Pos2, String)> = None;

        for (idx, n) in nodes.iter().enumerate() {
            let p = node_to_screen(n);
            let is_dragged = *dragged_node == Some(idx);
            let is_hovered = hover_pos.map_or(false, |hp| hp.distance(p) <= 12.0);
            if is_dragged || is_hovered {
                painter.circle_filled(
                    p,
                    9.5,
                    egui::Color32::from_rgba_unmultiplied(76, 165, 255, 75),
                );
                active_tooltip = Some((p, format!("({:.2}, {:.2})", n.x, n.y)));
            }
            painter.circle_filled(
                p,
                if is_dragged { 6.0 } else { 5.0 },
                if is_dragged {
                    egui::Color32::from_rgb(120, 210, 255)
                } else {
                    egui::Color32::WHITE
                },
            );
            painter.circle_stroke(
                p,
                if is_dragged { 6.0 } else { 5.0 },
                egui::Stroke::new(2.0_f32, egui::Color32::from_rgb(47, 118, 246)),
            );
        }

        if let Some((pos, text)) = active_tooltip {
            let tip_pos = egui::pos2(
                pos.x.clamp(plot.left() + 36.0, plot.right() - 36.0),
                (pos.y - 18.0).max(plot.top() + 10.0),
            );
            let tip_rect = egui::Rect::from_center_size(tip_pos, egui::vec2(72.0, 18.0));
            painter.rect_filled(
                tip_rect,
                egui::Rounding::same(4.0),
                egui::Color32::from_rgb(24, 32, 46),
            );
            painter.rect_stroke(
                tip_rect,
                egui::Rounding::same(4.0),
                egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(76, 165, 255)),
            );
            painter.text(
                tip_rect.center(),
                egui::Align2::CENTER_CENTER,
                text,
                egui::FontId::monospace(10.5),
                egui::Color32::WHITE,
            );
        }

        let axis_col = egui::Color32::from_rgb(145, 160, 185);
        painter.text(
            egui::pos2(plot.center().x, rect.bottom() - 10.0),
            egui::Align2::CENTER_CENTER,
            if lang == Language::ZhTw {
                "實體搖桿位移 (可直接拖曳白點)"
            } else {
                "Stick Input (Drag white nodes)"
            },
            egui::FontId::proportional(11.0),
            axis_col,
        );
        painter.text(
            egui::pos2(plot.left(), rect.top() + 10.0),
            egui::Align2::LEFT_CENTER,
            if lang == Language::ZhTw { "輸出靈敏度" } else { "Output" },
            egui::FontId::proportional(11.0),
            axis_col,
        );
    }

    fn draw_controller_feedback_card(
        &mut self,
        ui: &mut egui::Ui,
        lang: Language,
        rumble: ActiveRumbleState,
    ) {
        let mut requested_test: Option<(RumbleTestMode, u64)> = None;
        let mut stop_requested = false;
        let mut push_led_now = false;
        let mut rescan_requested = false;

        card_frame().show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(if lang == Language::ZhTw {
                        "🔍 重新掃描實體手把"
                    } else {
                        "🔍 Rescan Hardware"
                    })
                    .clicked()
                {
                    rescan_requested = true;
                }
                let status_col = if self.hw_status_ok {
                    egui::Color32::from_rgb(100, 225, 145)
                } else {
                    egui::Color32::from_rgb(245, 130, 115)
                };
                ui.colored_label(status_col, &self.hw_status_msg);
            });
            ui.add_space(4.0);
            ui.separator();
            ui.add_space(6.0);

            match self.controller_style {
                ControllerStyle::Xbox => {
                    ui.columns(2, |cols| {
                        cols[0].label(
                            egui::RichText::new(if lang == Language::ZhTw {
                                "Xbox 手把燈效與脈衝扳機"
                            } else {
                                "Xbox Guide LED & Impulse Triggers"
                            })
                            .strong()
                            .size(15.0)
                            .color(egui::Color32::from_rgb(95, 215, 130)),
                        );
                        cols[0].add_space(6.0);

                        cols[0].add(
                            egui::Slider::new(&mut self.xbox_fb.guide_led_brightness, 0..=100).text(
                                if lang == Language::ZhTw {
                                    "Xbox Guide 鍵亮度 (%)"
                                } else {
                                    "Guide LED Brightness (%)"
                                },
                            ),
                        );
                        cols[0].add_space(4.0);
                        cols[0].add(
                            egui::Slider::new(&mut self.xbox_fb.trigger_left, 0..=255).text(
                                if lang == Language::ZhTw {
                                    "左扳機馬達 (需 WinRT WGI)"
                                } else {
                                    "LT Impulse (WinRT WGI)"
                                },
                            ),
                        );
                        cols[0].add(
                            egui::Slider::new(&mut self.xbox_fb.trigger_right, 0..=255).text(
                                if lang == Language::ZhTw {
                                    "右扳機馬達 (需 WinRT WGI)"
                                } else {
                                    "RT Impulse (WinRT WGI)"
                                },
                            ),
                        );

                        cols[1].label(
                            egui::RichText::new(if lang == Language::ZhTw {
                                "Xbox 握把雙馬達實體震動測試 (XInput)"
                            } else {
                                "Xbox Grip Motors (Real XInput)"
                            })
                            .strong()
                            .size(15.0)
                            .color(egui::Color32::from_rgb(245, 185, 95)),
                        );
                        cols[1].add_space(6.0);

                        cols[1].add(
                            egui::Slider::new(&mut self.xbox_fb.grip_left, 0..=255).text(
                                if lang == Language::ZhTw {
                                    "左握把馬達 (低頻重震)"
                                } else {
                                    "Left Grip (Heavy)"
                                },
                            ),
                        );
                        cols[1].add(
                            egui::Slider::new(&mut self.xbox_fb.grip_right, 0..=255).text(
                                if lang == Language::ZhTw {
                                    "右握把馬達 (高頻細震)"
                                } else {
                                    "Right Grip (Light)"
                                },
                            ),
                        );

                        cols[1].horizontal_wrapped(|ui| {
                            if ui
                                .button(if lang == Language::ZhTw { "測左握把" } else { "Left Grip" })
                                .clicked()
                            {
                                requested_test = Some((RumbleTestMode::LeftOnly, 800));
                            }
                            if ui
                                .button(if lang == Language::ZhTw { "測右握把" } else { "Right Grip" })
                                .clicked()
                            {
                                requested_test = Some((RumbleTestMode::RightOnly, 800));
                            }
                            if ui
                                .button(if lang == Language::ZhTw { "雙握把全開" } else { "Both Grips" })
                                .clicked()
                            {
                                requested_test = Some((RumbleTestMode::Both, 900));
                            }
                            if ui
                                .button(if lang == Language::ZhTw { "停止" } else { "Stop" })
                                .clicked()
                            {
                                stop_requested = true;
                            }
                        });
                    });
                }

                ControllerStyle::PlayStation => {
                    let eff_rgb = self.effective_ps_lightbar_rgb();
                    ui.columns(2, |cols| {
                        cols[0].label(
                            egui::RichText::new(if lang == Language::ZhTw {
                                "DualSense 實體 RGB 燈條與玩家指示燈"
                            } else {
                                "DualSense Real RGB Lightbar & Player LEDs"
                            })
                            .strong()
                            .size(15.0)
                            .color(egui::Color32::from_rgb(125, 185, 255)),
                        );
                        cols[0].add_space(6.0);

                        cols[0].horizontal(|ui| {
                            ui.label(if lang == Language::ZhTw { "自訂燈條顏色：" } else { "Lightbar Color:" });
                            if ui.color_edit_button_srgb(&mut self.ps_fb.lightbar_rgb).changed() {
                                push_led_now = true;
                            }
                            ui.label(
                                egui::RichText::new(format!(
                                    "#{:02X}{:02X}{:02X}",
                                    eff_rgb[0], eff_rgb[1], eff_rgb[2]
                                ))
                                .monospace()
                                .color(egui::Color32::from_rgb(180, 195, 215)),
                            );
                        });

                        let swatches: &[(&str, [u8; 3])] = if lang == Language::ZhTw {
                            &[
                                ("PS 藍", [47, 118, 246]),
                                ("電競紅", [235, 55, 65]),
                                ("翡翠綠", [45, 210, 130]),
                                ("賽博紫", [175, 75, 245]),
                                ("琥珀金", [245, 180, 45]),
                                ("冰晶白", [235, 242, 255]),
                                ("關閉", [0, 0, 0]),
                            ]
                        } else {
                            &[
                                ("PS Blue", [47, 118, 246]),
                                ("Crimson", [235, 55, 65]),
                                ("Emerald", [45, 210, 130]),
                                ("Cyber Purple", [175, 75, 245]),
                                ("Amber Gold", [245, 180, 45]),
                                ("Ice White", [235, 242, 255]),
                                ("Off", [0, 0, 0]),
                            ]
                        };
                        cols[0].horizontal_wrapped(|ui| {
                            for &(name, rgb) in swatches {
                                let c32 = egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                                let btn = egui::Button::new(egui::RichText::new(name).size(12.5))
                                    .stroke(egui::Stroke::new(1.5_f32, c32));
                                if ui.add(btn).clicked() {
                                    self.ps_fb.lightbar_rgb = rgb;
                                    if rgb != [0, 0, 0] && self.ps_fb.lightbar_brightness < 0.1 {
                                        self.ps_fb.lightbar_brightness = 1.0;
                                    }
                                    push_led_now = true;
                                }
                            }
                        });

                        if cols[0]
                            .add(
                                egui::Slider::new(&mut self.ps_fb.lightbar_brightness, 0.0..=1.0).text(
                                    if lang == Language::ZhTw { "燈條亮度" } else { "Brightness" },
                                ),
                            )
                            .changed()
                        {
                            push_led_now = true;
                        }

                        cols[0].horizontal_wrapped(|ui| {
                            ui.label(if lang == Language::ZhTw { "玩家指示燈：" } else { "Player LED:" });
                            for (slot, lbl) in [(0, "OFF"), (1, "1P"), (2, "2P"), (3, "3P"), (4, "4P"), (5, "ALL")] {
                                if ui
                                    .selectable_value(&mut self.ps_fb.player_led, slot, lbl)
                                    .changed()
                                {
                                    push_led_now = true;
                                }
                            }
                        });

                        cols[1].label(
                            egui::RichText::new(if lang == Language::ZhTw {
                                "DualSense 實體觸覺震動測試 (USB/BT HID)"
                            } else {
                                "DualSense Real Haptics (USB/BT HID)"
                            })
                            .strong()
                            .size(15.0)
                            .color(egui::Color32::from_rgb(245, 185, 95)),
                        );
                        cols[1].add_space(6.0);

                        cols[1].add(
                            egui::Slider::new(&mut self.ps_fb.haptic_left, 0..=255).text(
                                if lang == Language::ZhTw { "左觸覺馬達 (低頻重震)" } else { "Left Actuator (Heavy)" },
                            ),
                        );
                        cols[1].add(
                            egui::Slider::new(&mut self.ps_fb.haptic_right, 0..=255).text(
                                if lang == Language::ZhTw { "右觸覺馬達 (高頻細震)" } else { "Right Actuator (Light)" },
                            ),
                        );
                        cols[1].add(
                            egui::Slider::new(&mut self.ps_fb.haptic_gain, 0.2..=1.5).text(
                                if lang == Language::ZhTw { "整體觸覺增益倍率" } else { "Haptic Gain" },
                            ),
                        );

                        cols[1].horizontal_wrapped(|ui| {
                            if ui
                                .button(if lang == Language::ZhTw { "測左致動器" } else { "Test Left" })
                                .clicked()
                            {
                                requested_test = Some((RumbleTestMode::LeftOnly, 800));
                            }
                            if ui
                                .button(if lang == Language::ZhTw { "測右致動器" } else { "Test Right" })
                                .clicked()
                            {
                                requested_test = Some((RumbleTestMode::RightOnly, 800));
                            }
                            if ui
                                .button(if lang == Language::ZhTw { "雙側觸覺脈衝" } else { "Pulse Both" })
                                .clicked()
                            {
                                requested_test = Some((RumbleTestMode::Both, 900));
                            }
                            if ui
                                .button(if lang == Language::ZhTw { "停止" } else { "Stop" })
                                .clicked()
                            {
                                stop_requested = true;
                            }
                            if ui
                                .button(if lang == Language::ZhTw { "套用燈效與扳機" } else { "Apply LED/Triggers" })
                                .clicked()
                            {
                                push_led_now = true;
                            }
                        });
                    });
                }

                ControllerStyle::SwitchPro => {
                    ui.columns(2, |cols| {
                        cols[0].label(
                            egui::RichText::new(if lang == Language::ZhTw {
                                "Switch Pro 實體藍光環與玩家燈"
                            } else {
                                "Switch Pro Real Home Ring & Player LEDs"
                            })
                            .strong()
                            .size(15.0)
                            .color(egui::Color32::from_rgb(235, 105, 105)),
                        );
                        cols[0].add_space(6.0);

                        if cols[0]
                            .add(
                                egui::Slider::new(&mut self.switch_fb.home_led_brightness, 0..=100).text(
                                    if lang == Language::ZhTw {
                                        "Home 鍵藍光環亮度 (%)"
                                    } else {
                                        "Home Ring LED (%)"
                                    },
                                ),
                            )
                            .changed()
                        {
                            push_led_now = true;
                        }
                        cols[0].horizontal_wrapped(|ui| {
                            ui.label(if lang == Language::ZhTw { "底部玩家燈號：" } else { "Player LED:" });
                            for (slot, lbl) in [(0, "OFF"), (1, "1P"), (2, "2P"), (3, "3P"), (4, "4P")] {
                                if ui
                                    .selectable_value(&mut self.switch_fb.player_led, slot, lbl)
                                    .changed()
                                {
                                    push_led_now = true;
                                }
                            }
                        });

                        cols[0].add_space(6.0);
                        cols[0].horizontal_wrapped(|ui| {
                            if ui
                                .button(if lang == Language::ZhTw { "標準平衡 (160/320Hz)" } else { "Balanced" })
                                .clicked()
                            {
                                self.switch_fb.left_freq_hz = 160;
                                self.switch_fb.right_freq_hz = 320;
                                self.switch_fb.left_amp = 180;
                                self.switch_fb.right_amp = 150;
                            }
                            if ui
                                .button(if lang == Language::ZhTw { "沉重低頻 (90/140Hz)" } else { "Deep Bass" })
                                .clicked()
                            {
                                self.switch_fb.left_freq_hz = 90;
                                self.switch_fb.right_freq_hz = 140;
                                self.switch_fb.left_amp = 230;
                                self.switch_fb.right_amp = 190;
                            }
                            if ui
                                .button(if lang == Language::ZhTw { "清脆細震 (420/640Hz)" } else { "Crisp Tap" })
                                .clicked()
                            {
                                self.switch_fb.left_freq_hz = 420;
                                self.switch_fb.right_freq_hz = 640;
                                self.switch_fb.left_amp = 140;
                                self.switch_fb.right_amp = 175;
                            }
                        });

                        cols[1].label(
                            egui::RichText::new(if lang == Language::ZhTw {
                                "Switch Pro 實體 HD 震動調教 (HID 0x10)"
                            } else {
                                "Switch Pro Real HD Rumble (HID 0x10)"
                            })
                            .strong()
                            .size(15.0)
                            .color(egui::Color32::from_rgb(245, 185, 95)),
                        );
                        cols[1].add_space(4.0);

                        cols[1].add(
                            egui::Slider::new(&mut self.switch_fb.left_amp, 0..=255).text(
                                if lang == Language::ZhTw { "左 HD 馬達振幅" } else { "Left Amplitude" },
                            ),
                        );
                        cols[1].add(
                            egui::Slider::new(&mut self.switch_fb.left_freq_hz, 40..=1250).text(
                                if lang == Language::ZhTw { "左 HD 頻率 (Hz)" } else { "Left Freq (Hz)" },
                            ),
                        );
                        cols[1].add(
                            egui::Slider::new(&mut self.switch_fb.right_amp, 0..=255).text(
                                if lang == Language::ZhTw { "右 HD 馬達振幅" } else { "Right Amplitude" },
                            ),
                        );
                        cols[1].add(
                            egui::Slider::new(&mut self.switch_fb.right_freq_hz, 40..=1250).text(
                                if lang == Language::ZhTw { "右 HD 頻率 (Hz)" } else { "Right Freq (Hz)" },
                            ),
                        );

                        cols[1].horizontal_wrapped(|ui| {
                            if ui
                                .button(if lang == Language::ZhTw { "測左 HD 馬達" } else { "Test Left HD" })
                                .clicked()
                            {
                                requested_test = Some((RumbleTestMode::LeftOnly, 800));
                            }
                            if ui
                                .button(if lang == Language::ZhTw { "測右 HD 馬達" } else { "Test Right HD" })
                                .clicked()
                            {
                                requested_test = Some((RumbleTestMode::RightOnly, 800));
                            }
                            if ui
                                .button(if lang == Language::ZhTw { "雙側 HD 共振" } else { "Test Both HD" })
                                .clicked()
                            {
                                requested_test = Some((RumbleTestMode::Both, 900));
                            }
                            if ui
                                .button(if lang == Language::ZhTw { "停止" } else { "Stop" })
                                .clicked()
                            {
                                stop_requested = true;
                            }
                        });
                    });
                }
            }
        });

        if rescan_requested {
            self.detected_devices = self.hw.scan_connected();
            if self.detected_devices.is_empty() {
                self.hw_status_ok = false;
                self.hw_status_msg = if lang == Language::ZhTw {
                    "尚未偵測到實體手把（請確認 USB/藍牙已連線）".to_string()
                } else {
                    "No physical controller detected (check USB/Bluetooth connection)".to_string()
                };
            } else {
                self.hw_status_ok = true;
                self.hw_status_msg = if lang == Language::ZhTw {
                    format!("已連線實體裝置：{}", self.detected_devices.join(" / "))
                } else {
                    format!("Connected hardware: {}", self.detected_devices.join(" / "))
                };
            }
        }
        if stop_requested {
            self.stop_rumble_test();
        } else if let Some((mode, ms)) = requested_test {
            self.trigger_rumble_test(mode, ms);
        } else if push_led_now {
            self.apply_hardware_feedback(rumble.left_grip, rumble.right_grip, true);
        }
    }

    fn draw_layout_editor(&mut self, ui: &mut egui::Ui, lang: Language) {
        let rumble = self.active_rumble_state();
        let ps_eff_rgb = self.effective_ps_lightbar_rgb();
        let mut trigger_changed = false;
        let mut mapper_dirty = false;

        // Top Toolbar Card: Live Engine Switch + Profile Management + Controller Model + Presets
        card_frame().show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                let engine_btn = if self.mapping_enabled {
                    egui::Button::new(
                        egui::RichText::new(if lang == Language::ZhTw {
                            "🟢 實體鍵鼠映射：運作中"
                        } else {
                            "🟢 Live Mapping: ON"
                        })
                        .strong()
                        .color(egui::Color32::WHITE),
                    )
                    .fill(egui::Color32::from_rgb(32, 138, 78))
                } else {
                    egui::Button::new(
                        egui::RichText::new(if lang == Language::ZhTw {
                            "⚪ 實體鍵鼠映射：已暫停"
                        } else {
                            "⚪ Live Mapping: PAUSED"
                        })
                        .strong(),
                    )
                    .fill(egui::Color32::from_rgb(64, 70, 82))
                };
                if ui.add(engine_btn).clicked() {
                    self.mapping_enabled = !self.mapping_enabled;
                    mapper_dirty = true;
                }

                if ui
                    .add(
                        egui::Slider::new(&mut self.cursor_speed, 4.0..=30.0)
                            .fixed_decimals(0)
                            .text(if lang == Language::ZhTw { "游標速度" } else { "Cursor" }),
                    )
                    .changed()
                {
                    mapper_dirty = true;
                }

                ui.separator();
                if !self.scroll_speed.is_finite() || self.scroll_speed <= 0.01 {
                    self.scroll_speed = 1.0;
                }
                ui.horizontal(|ui| {
                    ui.label(if lang == Language::ZhTw { "🖱 滑鼠滾輪速度" } else { "🖱 Mouse Scroll Speed" });
                    ui.spacing_mut().slider_width = 160.0;
                    ui.add(egui::Slider::new(&mut self.scroll_speed, 0.2..=5.0).suffix("x"));
                    if ui.button("1.0x").clicked() {
                        self.scroll_speed = 1.0;
                    }
                });
                crate::input_mapper::set_scroll_speed(self.scroll_speed);

                if self.live_pad.connected {
                    ui.colored_label(
                        egui::Color32::from_rgb(100, 225, 145),
                        format!(
                            "{}: {} · L({:+.1},{:+.1}) R({:+.1},{:+.1})",
                            if lang == Language::ZhTw { "輸入源" } else { "Source" },
                            self.live_pad.source_name,
                            self.live_pad.lx,
                            self.live_pad.ly,
                            self.live_pad.rx,
                            self.live_pad.ry
                        ),
                    );
                } else {
                    ui.colored_label(
                        egui::Color32::from_rgb(235, 165, 95),
                        if lang == Language::ZhTw {
                            "等待實體手把輸入訊號..."
                        } else {
                            "Waiting for physical controller input..."
                        },
                    );
                }
            });

            ui.add_space(4.0);
            ui.separator();
            ui.add_space(4.0);

            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(if lang == Language::ZhTw { "設定檔" } else { "Profile" })
                        .strong()
                        .color(egui::Color32::from_rgb(160, 175, 200)),
                );

                let mut load_target: Option<String> = None;
                egui::ComboBox::from_id_salt("visual_profile_combo")
                    .selected_text(&self.current_profile_name)
                    .show_ui(ui, |ui| {
                        for name in &self.saved_profiles {
                            if ui
                                .selectable_label(&self.current_profile_name == name, name)
                                .clicked()
                            {
                                load_target = Some(name.clone());
                            }
                        }
                    });
                if let Some(target) = load_target {
                    self.load_visual_profile(&target);
                }

                if ui
                    .button(if lang == Language::ZhTw { "💾 儲存設定檔" } else { "💾 Save" })
                    .clicked()
                {
                    let name = self.current_profile_name.clone();
                    self.save_visual_profile(&name);
                }

                ui.separator();

                ui.add(
                    egui::TextEdit::singleline(&mut self.new_profile_input)
                        .desired_width(130.0)
                        .hint_text(if lang == Language::ZhTw {
                            "輸入新設定檔名稱"
                        } else {
                            "New profile name"
                        }),
                );
                if ui
                    .button(if lang == Language::ZhTw { "+ 新增並儲存" } else { "+ Create" })
                    .clicked()
                    && !self.new_profile_input.trim().is_empty()
                {
                    let new_name = self.new_profile_input.clone();
                    self.new_profile_input.clear();
                    self.save_visual_profile(&new_name);
                }

                if let Some(msg) = &self.profile_status_msg {
                    ui.colored_label(egui::Color32::from_rgb(110, 215, 155), msg);
                }
            });

            ui.add_space(4.0);
            ui.separator();
            ui.add_space(4.0);

            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(if lang == Language::ZhTw {
                        "手把型號"
                    } else {
                        "Controller"
                    })
                    .strong()
                    .color(egui::Color32::from_rgb(160, 175, 200)),
                );
                for style in [
                    ControllerStyle::Xbox,
                    ControllerStyle::PlayStation,
                    ControllerStyle::SwitchPro,
                ] {
                    if ui
                        .selectable_label(self.controller_style == style, style.label(lang))
                        .clicked()
                    {
                        if self.controller_style != style {
                            self.stop_rumble_test();
                            self.controller_style = style;
                            mapper_dirty = true;
                        }
                    }
                }

                ui.separator();

                ui.label(
                    egui::RichText::new(if lang == Language::ZhTw {
                        "快速配置"
                    } else {
                        "Presets"
                    })
                    .strong()
                    .color(egui::Color32::from_rgb(160, 175, 200)),
                );
                if ui
                    .button(if lang == Language::ZhTw { "桌面滑鼠" } else { "Desktop Mouse" })
                    .clicked()
                {
                    self.bindings = default_desktop_bindings_for(self.controller_style);
                    mapper_dirty = true;
                }
                if ui
                    .button(if lang == Language::ZhTw { "FPS 鍵鼠" } else { "FPS KBM" })
                    .clicked()
                {
                    self.bindings = default_fps_bindings();
                    mapper_dirty = true;
                }
                if ui
                    .button(if lang == Language::ZhTw { "標準虛擬手把" } else { "Standard Gamepad" })
                    .clicked()
                {
                    self.bindings = default_gamepad_passthrough_bindings();
                    mapper_dirty = true;
                }
            });
        });

        ui.add_space(10.0);

        let style = self.controller_style;
        let live_btns = self.live_pad.buttons;

        ui.columns(2, |columns| {
            card_frame().show(&mut columns[0], |ui| {
                let title = if lang == Language::ZhTw {
                    format!("{} — 點擊自訂（按下實體按鍵會即時亮綠燈）", style.label(lang))
                } else {
                    format!("{} — Click to remap (Physical press glows green)", style.label(lang))
                };
                ui.label(egui::RichText::new(title).strong().size(15.0));
                ui.add_space(4.0);

                let desired = egui::vec2(ui.available_width().max(430.0), 355.0);
                let (rect, response) = ui.allocate_exact_size(desired, egui::Sense::click());
                let painter = ui.painter_at(rect);

                painter.rect_filled(
                    rect,
                    egui::Rounding::same(10.0),
                    egui::Color32::from_rgb(14, 18, 26),
                );
                painter.rect_stroke(
                    rect,
                    egui::Rounding::same(10.0),
                    egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(35, 43, 58)),
                );

                let max_intensity = rumble
                    .left_grip
                    .max(rumble.right_grip)
                    .max(rumble.left_trigger)
                    .max(rumble.right_trigger);
                let shake_vec = if max_intensity > 0 {
                    let t = self.start_instant.elapsed().as_secs_f32();
                    let amp = (max_intensity as f32 / 255.0) * 3.2;
                    let freq = rumble.freq_hz.max(30.0);
                    egui::vec2((t * freq).sin() * amp, (t * freq * 1.3).cos() * amp * 0.6)
                } else {
                    egui::Vec2::ZERO
                };

                let c = rect.center() + egui::vec2(0.0, 18.0) + shake_vec;

                // --- 高精度 Cubic Bézier 向量繪圖輔助工具 ---
                let eval_bezier_chain = |segments: &[([f32; 2], [f32; 2], [f32; 2], [f32; 2])], steps: usize| -> Vec<egui::Vec2> {
                    let mut out = Vec::with_capacity(segments.len() * steps + 1);
                    for (seg_idx, &(p0, p1, p2, p3)) in segments.iter().enumerate() {
                        let start = if seg_idx == 0 { 0 } else { 1 };
                        for i in start..=steps {
                            let t = i as f32 / steps as f32;
                            let mt = 1.0 - t;
                            let mt2 = mt * mt;
                            let t2 = t * t;
                            let x = mt2 * mt * p0[0]
                                + 3.0 * mt2 * t * p1[0]
                                + 3.0 * mt * t2 * p2[0]
                                + t2 * t * p3[0];
                            let y = mt2 * mt * p0[1]
                                + 3.0 * mt2 * t * p1[1]
                                + 3.0 * mt * t2 * p2[1]
                                + t2 * t * p3[1];
                            out.push(egui::vec2(x, y));
                        }
                    }
                    out
                };

                let build_symmetric_path = |top_right: &[egui::Vec2], bot_right: &[egui::Vec2]| -> Vec<egui::Vec2> {
                    let mut path = Vec::with_capacity((top_right.len() + bot_right.len()) * 2);
                    path.extend_from_slice(top_right);
                    for v in bot_right.iter().rev().skip(1) {
                        path.push(*v);
                    }
                    for v in bot_right.iter().skip(1) {
                        path.push(egui::vec2(-v.x, v.y));
                    }
                    for v in top_right.iter().rev().skip(1) {
                        if v.x.abs() > 0.01 {
                            path.push(egui::vec2(-v.x, v.y));
                        }
                    }
                    path
                };

                let fill_vector_poly = |pts: &[egui::Pos2], fill: egui::Color32| {
                    let n = pts.len();
                    if n < 3 {
                        return;
                    }
                    let mut area2 = 0.0_f32;
                    for i in 0..n {
                        let p = pts[i];
                        let q = pts[(i + 1) % n];
                        area2 += p.x * q.y - q.x * p.y;
                    }
                    let mut verts: Vec<usize> = if area2 >= 0.0 {
                        (0..n).collect()
                    } else {
                        (0..n).rev().collect()
                    };

                    let cross = |a: egui::Pos2, b: egui::Pos2, c: egui::Pos2| -> f32 {
                        (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
                    };
                    let pt_in_tri = |p: egui::Pos2, a: egui::Pos2, b: egui::Pos2, c: egui::Pos2| -> bool {
                        let c1 = cross(a, b, p);
                        let c2 = cross(b, c, p);
                        let c3 = cross(c, a, p);
                        c1 >= -1e-4 && c2 >= -1e-4 && c3 >= -1e-4
                    };

                    let mut mesh = egui::Mesh::default();
                    for &p in pts {
                        mesh.colored_vertex(p, fill);
                    }

                    let mut guard = 0usize;
                    let max_guard = n * n + 16;
                    while verts.len() > 3 && guard < max_guard {
                        guard += 1;
                        let m = verts.len();
                        let mut clipped = false;
                        for i in 0..m {
                            let i0 = verts[(i + m - 1) % m];
                            let i1 = verts[i];
                            let i2 = verts[(i + 1) % m];
                            let (a, b, c_pt) = (pts[i0], pts[i1], pts[i2]);
                            if cross(a, b, c_pt) <= 1e-4 {
                                continue;
                            }
                            let mut has_inside = false;
                            for &vi in &verts {
                                if vi == i0 || vi == i1 || vi == i2 {
                                    continue;
                                }
                                if pt_in_tri(pts[vi], a, b, c_pt) {
                                    has_inside = true;
                                    break;
                                }
                            }
                            if !has_inside {
                                mesh.add_triangle(i0 as u32, i1 as u32, i2 as u32);
                                verts.remove(i);
                                clipped = true;
                                break;
                            }
                        }
                        if !clipped {
                            let i0 = verts[0];
                            let i1 = verts[1];
                            let i2 = verts[2];
                            mesh.add_triangle(i0 as u32, i1 as u32, i2 as u32);
                            verts.remove(1);
                        }
                    }
                    if verts.len() == 3 {
                        mesh.add_triangle(verts[0] as u32, verts[1] as u32, verts[2] as u32);
                    }
                    painter.add(egui::Shape::mesh(mesh));
                };

                let draw_vector_path = |local_pts: &[egui::Vec2],
                                        offset: egui::Vec2,
                                        fill: Option<egui::Color32>,
                                        stroke: egui::Stroke| {
                    let world: Vec<egui::Pos2> = local_pts.iter().map(|v| c + offset + *v).collect();
                    if let Some(col) = fill {
                        fill_vector_poly(&world, col);
                    }
                    if stroke.width > 0.0 && stroke.color.a() > 0 {
                        painter.add(egui::Shape::closed_line(world, stroke));
                    }
                };

                // 1. 肩部護翼底座（精準銜接主機身上緣 y=-72 與 LT/LB/RT/RB 按鈕）
                for side in [-1.0_f32, 1.0_f32] {
                    let mount_pts = eval_bezier_chain(
                        &[
                            ([side * 52.0, -70.0], [side * 60.0, -96.0], [side * 70.0, -118.0], [side * 88.0, -118.0]),
                            ([side * 88.0, -118.0], [side * 106.0, -118.0], [side * 116.0, -96.0], [side * 124.0, -68.0]),
                            ([side * 124.0, -68.0], [side * 100.0, -74.0], [side * 74.0, -74.0], [side * 52.0, -70.0]),
                        ],
                        14,
                    );
                    draw_vector_path(
                        &mount_pts,
                        egui::Vec2::ZERO,
                        Some(egui::Color32::from_rgb(22, 26, 35)),
                        egui::Stroke::new(1.2, egui::Color32::from_rgb(54, 64, 82)),
                    );
                }

                // 2. 各款式專屬 Cubic Bézier 主機身輪廓（完整包覆所有按鍵、搖桿、十字鍵與指示燈）
                let (shell_fill, shell_rim, top_segs, bot_segs) = match style {
                    ControllerStyle::Xbox => (
                        egui::Color32::from_rgb(38, 43, 54),
                        egui::Color32::from_rgb(86, 102, 128),
                        vec![
                            ([0.0, -72.0], [24.0, -72.0], [46.0, -77.0], [76.0, -75.0]),
                            ([76.0, -75.0], [116.0, -73.0], [142.0, -54.0], [152.0, -14.0]),
                            ([152.0, -14.0], [160.0, 22.0], [149.0, 76.0], [128.0, 118.0]),
                            ([128.0, 118.0], [120.0, 131.0], [104.0, 132.0], [96.0, 121.0]),
                        ],
                        vec![
                            ([0.0, 58.0], [28.0, 58.0], [50.0, 60.0], [64.0, 72.0]),
                            ([64.0, 72.0], [76.0, 83.0], [82.0, 98.0], [88.0, 110.0]),
                            ([88.0, 110.0], [91.0, 115.0], [94.0, 118.0], [96.0, 121.0]),
                        ],
                    ),
                    ControllerStyle::PlayStation => (
                        egui::Color32::from_rgb(228, 233, 242),
                        egui::Color32::from_rgb(104, 152, 232),
                        vec![
                            ([0.0, -68.0], [32.0, -68.0], [56.0, -73.0], [86.0, -73.0]),
                            ([86.0, -73.0], [122.0, -73.0], [146.0, -52.0], [154.0, -10.0]),
                            ([154.0, -10.0], [160.0, 26.0], [147.0, 84.0], [126.0, 128.0]),
                            ([126.0, 128.0], [118.0, 140.0], [104.0, 140.0], [97.0, 127.0]),
                        ],
                        vec![
                            ([0.0, 60.0], [26.0, 60.0], [48.0, 62.0], [63.0, 74.0]),
                            ([63.0, 74.0], [75.0, 85.0], [83.0, 103.0], [90.0, 117.0]),
                            ([90.0, 117.0], [93.0, 122.0], [95.0, 125.0], [97.0, 127.0]),
                        ],
                    ),
                    ControllerStyle::SwitchPro => (
                        egui::Color32::from_rgb(46, 49, 57),
                        egui::Color32::from_rgb(206, 84, 88),
                        vec![
                            ([0.0, -75.0], [34.0, -75.0], [60.0, -75.0], [86.0, -73.0]),
                            ([86.0, -73.0], [120.0, -71.0], [142.0, -51.0], [150.0, -12.0]),
                            ([150.0, -12.0], [156.0, 22.0], [145.0, 74.0], [124.0, 115.0]),
                            ([124.0, 115.0], [116.0, 127.0], [101.0, 127.0], [93.0, 116.0]),
                        ],
                        vec![
                            ([0.0, 68.0], [28.0, 68.0], [48.0, 69.0], [62.0, 78.0]),
                            ([62.0, 78.0], [74.0, 86.0], [80.0, 99.0], [86.0, 108.0]),
                            ([86.0, 108.0], [89.0, 112.0], [91.0, 114.0], [93.0, 116.0]),
                        ],
                    ),
                };

                let top_r = eval_bezier_chain(&top_segs, 18);
                let bot_r = eval_bezier_chain(&bot_segs, 22);
                let body_outline = build_symmetric_path(&top_r, &bot_r);

                // 3. 底部投影與雙馬達震動光環
                let shadow_col = egui::Color32::from_black_alpha(95);
                draw_vector_path(
                    &body_outline,
                    egui::vec2(0.0, 9.0),
                    Some(shadow_col),
                    egui::Stroke::NONE,
                );

                if rumble.left_grip > 0 {
                    let a = ((rumble.left_grip as f32 / 255.0) * 135.0) as u8;
                    painter.circle_stroke(
                        c + egui::vec2(-114.0, 96.0),
                        34.0,
                        egui::Stroke::new(3.0_f32, egui::Color32::from_rgba_unmultiplied(245, 165, 55, a)),
                    );
                }
                if rumble.right_grip > 0 {
                    let a = ((rumble.right_grip as f32 / 255.0) * 135.0) as u8;
                    painter.circle_stroke(
                        c + egui::vec2(114.0, 96.0),
                        34.0,
                        egui::Stroke::new(3.0_f32, egui::Color32::from_rgba_unmultiplied(76, 175, 255, a)),
                    );
                }

                // 填充主外殼並繪製連續抗鋸齒向量邊框
                draw_vector_path(
                    &body_outline,
                    egui::Vec2::ZERO,
                    Some(shell_fill),
                    egui::Stroke::new(2.0_f32, shell_rim),
                );

                // 4. 次級分件與分模線（避開所有按鍵與搖桿區域）
                match style {
                    ControllerStyle::Xbox => {
                        for side in [-1.0_f32, 1.0_f32] {
                            let seam = eval_bezier_chain(
                                &[
                                    ([side * 142.0, 18.0], [side * 128.0, 38.0], [side * 106.0, 56.0], [side * 74.0, 74.0]),
                                ],
                                18,
                            );
                            let seam_pts: Vec<egui::Pos2> = seam.iter().map(|v| c + *v).collect();
                            painter.add(egui::Shape::line(
                                seam_pts,
                                egui::Stroke::new(1.3, egui::Color32::from_rgb(24, 28, 36)),
                            ));
                        }
                        painter.circle_stroke(
                            c + egui::vec2(0.0, -40.0),
                            18.5,
                            egui::Stroke::new(1.2, egui::Color32::from_rgb(62, 74, 94)),
                        );
                    }
                    ControllerStyle::PlayStation => {
                        // DualSense 雙色消光黑中框：從觸控板兩側往內收束包覆雙搖桿與 PS 鍵，不遮擋十字鍵與 △○×□
                        let core_top = eval_bezier_chain(
                            &[
                                ([0.0, -64.0], [26.0, -64.0], [42.0, -62.0], [46.0, -46.0]),
                                ([46.0, -46.0], [44.0, -24.0], [48.0, -4.0], [66.0, 14.0]),
                                ([66.0, 14.0], [76.0, 32.0], [82.0, 76.0], [93.0, 114.0]),
                            ],
                            16,
                        );
                        let core_bot = eval_bezier_chain(
                            &[
                                ([0.0, 58.0], [26.0, 58.0], [48.0, 60.0], [63.0, 72.0]),
                                ([63.0, 72.0], [75.0, 83.0], [84.0, 100.0], [93.0, 114.0]),
                            ],
                            18,
                        );
                        let black_core = build_symmetric_path(&core_top, &core_bot);
                        draw_vector_path(
                            &black_core,
                            egui::Vec2::ZERO,
                            Some(egui::Color32::from_rgb(24, 28, 36)),
                            egui::Stroke::new(1.4, egui::Color32::from_rgb(76, 92, 124)),
                        );
                    }
                    ControllerStyle::SwitchPro => {
                        // Switch Pro 左右獨立握把外殼分件線（沿外側握把弧線，不橫切按鍵）
                        for side in [-1.0_f32, 1.0_f32] {
                            let grip_part = eval_bezier_chain(
                                &[
                                    ([side * 134.0, -26.0], [side * 148.0, -6.0], [side * 152.0, 28.0], [side * 141.0, 74.0]),
                                    ([side * 141.0, 74.0], [side * 134.0, 98.0], [side * 124.0, 116.0], [side * 114.0, 123.0]),
                                    ([side * 114.0, 123.0], [side * 102.0, 125.0], [side * 92.0, 118.0], [side * 86.0, 106.0]),
                                    ([side * 86.0, 106.0], [side * 80.0, 92.0], [side * 76.0, 78.0], [side * 74.0, 66.0]),
                                    ([side * 74.0, 66.0], [side * 96.0, 44.0], [side * 122.0, 10.0], [side * 134.0, -26.0]),
                                ],
                                14,
                            );
                            draw_vector_path(
                                &grip_part,
                                egui::Vec2::ZERO,
                                Some(egui::Color32::from_rgb(31, 33, 39)),
                                egui::Stroke::new(1.3, egui::Color32::from_rgb(68, 72, 82)),
                            );
                        }
                    }
                }

                let click_pos = if response.clicked() && !self.listening_for_bind {
                    response.interact_pointer_pos()
                } else {
                    None
                };
                let hover_pos = response.hover_pos();

                let selected_cell = Cell::new(self.selected_button);
                let hovered_cell: Cell<Option<PadButton>> = Cell::new(None);

                let lt_off = egui::vec2(-88.0, -108.0);
                let lb_off = egui::vec2(-88.0, -84.0);
                let rt_off = egui::vec2(88.0, -108.0);
                let rb_off = egui::vec2(88.0, -84.0);
                let (ls_off, rs_off, view_off) = match style {
                    ControllerStyle::PlayStation => (
                        egui::vec2(-46.0, 32.0),
                        egui::vec2(46.0, 32.0),
                        egui::vec2(-56.0, -48.0),
                    ),
                    ControllerStyle::Xbox => (
                        egui::vec2(-88.0, -22.0),
                        egui::vec2(46.0, 32.0),
                        egui::vec2(-26.0, -16.0),
                    ),
                    ControllerStyle::SwitchPro => (
                        egui::vec2(-88.0, -22.0),
                        egui::vec2(46.0, 32.0),
                        egui::vec2(-34.0, -42.0),
                    ),
                };
                let north_off = egui::vec2(88.0, -44.0);
                let west_off = egui::vec2(64.0, -20.0);
                let east_off = egui::vec2(112.0, -20.0);
                let south_off = egui::vec2(88.0, 4.0);

                let left_margin_x = rect.left() + 8.0;
                let right_margin_x = rect.right() - 8.0;
                let draw_badge = |btn: PadButton, btn_offset: egui::Vec2, badge_y: f32, is_left: bool| {
                    let tag = self.short_action_tag(btn);
                    let w = (tag.chars().count() as f32 * 6.5 + 14.0).clamp(44.0, 74.0);
                    let h = 18.0_f32;
                    let box_rect = if is_left {
                        egui::Rect::from_min_size(
                            egui::pos2(left_margin_x, c.y + badge_y - h * 0.5),
                            egui::vec2(w, h),
                        )
                    } else {
                        egui::Rect::from_min_size(
                            egui::pos2(right_margin_x - w, c.y + badge_y - h * 0.5),
                            egui::vec2(w, h),
                        )
                    };

                    let is_hovered = hover_pos.map_or(false, |p| box_rect.contains(p));
                    if is_hovered {
                        hovered_cell.set(Some(btn));
                    }
                    if let Some(pos) = click_pos {
                        if box_rect.contains(pos) {
                            selected_cell.set(btn);
                        }
                    }

                    let is_sel = selected_cell.get() == btn;
                    let is_phys = live_btns[btn.as_index()];
                    let active = is_sel || is_hovered || is_phys;

                    let line_start = if is_left {
                        egui::pos2(box_rect.right(), box_rect.center().y)
                    } else {
                        egui::pos2(box_rect.left(), box_rect.center().y)
                    };
                    let btn_center = c + btn_offset;
                    let elbow = egui::pos2(
                        if is_left {
                            (line_start.x + 12.0).min(btn_center.x)
                        } else {
                            (line_start.x - 12.0).max(btn_center.x)
                        },
                        line_start.y,
                    );
                    let line_col = if is_phys {
                        egui::Color32::from_rgb(75, 235, 145)
                    } else if active {
                        egui::Color32::from_rgb(90, 165, 255)
                    } else {
                        egui::Color32::from_rgba_unmultiplied(110, 125, 150, 85)
                    };
                    let stroke = egui::Stroke::new(if active { 1.5_f32 } else { 1.0_f32 }, line_col);
                    painter.line_segment([line_start, elbow], stroke);
                    painter.line_segment([elbow, btn_center], stroke);

                    let bg = if is_phys {
                        egui::Color32::from_rgb(30, 145, 85)
                    } else if is_sel {
                        egui::Color32::from_rgb(38, 92, 190)
                    } else if is_hovered {
                        egui::Color32::from_rgb(44, 54, 72)
                    } else {
                        egui::Color32::from_rgb(24, 30, 42)
                    };
                    let border = if is_phys {
                        egui::Color32::from_rgb(115, 255, 175)
                    } else if active {
                        egui::Color32::from_rgb(110, 175, 255)
                    } else {
                        egui::Color32::from_rgb(56, 68, 90)
                    };
                    let text_col = if tag == "OFF" {
                        egui::Color32::from_rgb(120, 130, 145)
                    } else {
                        egui::Color32::from_rgb(230, 238, 252)
                    };
                    painter.rect_filled(box_rect, egui::Rounding::same(4.0), bg);
                    painter.rect_stroke(box_rect, egui::Rounding::same(4.0), egui::Stroke::new(1.0_f32, border));
                    painter.text(
                        box_rect.center(),
                        egui::Align2::CENTER_CENTER,
                        tag,
                        egui::FontId::proportional(10.5),
                        text_col,
                    );
                };

                // 左側標籤依實際垂直高度由上而下排列，避免導線交叉
                draw_badge(PadButton::Lt, lt_off, -108.0, true);
                draw_badge(PadButton::Lb, lb_off, -82.0, true);
                match style {
                    ControllerStyle::PlayStation => {
                        draw_badge(PadButton::View, view_off, -46.0, true);
                        draw_badge(PadButton::LStick, ls_off, 32.0, true);
                    }
                    ControllerStyle::Xbox => {
                        draw_badge(PadButton::LStick, ls_off, -34.0, true);
                        draw_badge(PadButton::View, view_off, -6.0, true);
                    }
                    ControllerStyle::SwitchPro => {
                        draw_badge(PadButton::View, view_off, -42.0, true);
                        draw_badge(PadButton::LStick, ls_off, -16.0, true);
                        draw_badge(PadButton::Touchpad, egui::vec2(-22.0, -14.0), 14.0, true);
                    }
                }

                draw_badge(PadButton::Rt, rt_off, -108.0, false);
                draw_badge(PadButton::Rb, rb_off, -82.0, false);
                draw_badge(PadButton::North, north_off, -46.0, false);
                draw_badge(PadButton::East, east_off, -18.0, false);
                draw_badge(PadButton::South, south_off, 10.0, false);
                draw_badge(PadButton::RStick, rs_off, 52.0, false);

                let draw_rect_btn = |btn: PadButton, offset: egui::Vec2, size: egui::Vec2, radius: f32| {
                    let btn_rect = egui::Rect::from_center_size(c + offset, size);
                    let is_hovered = hover_pos.map_or(false, |p| btn_rect.contains(p));
                    if is_hovered {
                        hovered_cell.set(Some(btn));
                    }
                    if let Some(pos) = click_pos {
                        if btn_rect.contains(pos) {
                            selected_cell.set(btn);
                        }
                    }
                    let selected = selected_cell.get() == btn;
                    let is_phys = live_btns[btn.as_index()];
                    let fill = if is_phys {
                        egui::Color32::from_rgb(42, 185, 105)
                    } else if selected {
                        egui::Color32::from_rgb(47, 118, 246)
                    } else if is_hovered {
                        egui::Color32::from_rgb(66, 78, 98)
                    } else {
                        egui::Color32::from_rgb(46, 53, 66)
                    };
                    let stroke_col = if is_phys {
                        egui::Color32::from_rgb(165, 255, 195)
                    } else if selected {
                        egui::Color32::WHITE
                    } else if is_hovered {
                        egui::Color32::from_rgb(130, 175, 255)
                    } else {
                        egui::Color32::from_rgb(100, 112, 134)
                    };
                    painter.rect_filled(btn_rect, egui::Rounding::same(radius), fill);
                    painter.rect_stroke(
                        btn_rect,
                        egui::Rounding::same(radius),
                        egui::Stroke::new(if selected || is_phys { 2.2_f32 } else { 1.5_f32 }, stroke_col),
                    );
                    if style == ControllerStyle::SwitchPro && btn == PadButton::Touchpad {
                        painter.circle_stroke(
                            btn_rect.center(),
                            5.0,
                            egui::Stroke::new(1.6_f32, egui::Color32::WHITE),
                        );
                    } else {
                        painter.text(
                            btn_rect.center(),
                            egui::Align2::CENTER_CENTER,
                            btn.short_label(style),
                            egui::FontId::proportional(11.0),
                            egui::Color32::WHITE,
                        );
                    }
                };

                let draw_circle_btn = |btn: PadButton, offset: egui::Vec2, radius: f32, accent: egui::Color32| {
                    let center = c + offset;
                    let is_hovered = hover_pos.map_or(false, |p| p.distance(center) <= radius + 3.0);
                    if is_hovered {
                        hovered_cell.set(Some(btn));
                    }
                    if let Some(pos) = click_pos {
                        if pos.distance(center) <= radius + 4.0 {
                            selected_cell.set(btn);
                        }
                    }
                    let selected = selected_cell.get() == btn;
                    let is_phys = live_btns[btn.as_index()];
                    if selected || is_hovered || is_phys {
                        let glow = if is_phys {
                            egui::Color32::from_rgba_unmultiplied(65, 235, 135, 110)
                        } else {
                            egui::Color32::from_rgba_unmultiplied(47, 118, 246, if selected { 70 } else { 40 })
                        };
                        painter.circle_filled(center, radius + 4.5, glow);
                    }
                    let fill = if is_phys {
                        egui::Color32::from_rgb(42, 185, 105)
                    } else if selected {
                        egui::Color32::from_rgb(47, 118, 246)
                    } else if is_hovered {
                        egui::Color32::from_rgb(66, 76, 94)
                    } else if style == ControllerStyle::PlayStation
                        && matches!(btn, PadButton::North | PadButton::East | PadButton::South | PadButton::West)
                    {
                        egui::Color32::from_rgb(28, 32, 42)
                    } else {
                        egui::Color32::from_rgb(38, 43, 54)
                    };
                    let stroke_col = if is_phys {
                        egui::Color32::from_rgb(165, 255, 195)
                    } else if selected {
                        egui::Color32::WHITE
                    } else if is_hovered {
                        egui::Color32::from_rgb(130, 175, 255)
                    } else {
                        accent
                    };
                    painter.circle_filled(center, radius, fill);
                    painter.circle_stroke(
                        center,
                        radius,
                        egui::Stroke::new(if selected || is_phys { 2.2_f32 } else { 1.6_f32 }, stroke_col),
                    );

                    let sym_col = if is_phys || selected || is_hovered {
                        egui::Color32::WHITE
                    } else if style == ControllerStyle::PlayStation
                        && matches!(btn, PadButton::North | PadButton::East | PadButton::South | PadButton::West)
                    {
                        accent
                    } else {
                        egui::Color32::WHITE
                    };

                    match (style, btn) {
                        (ControllerStyle::PlayStation, PadButton::North) => {
                            let r = radius * 0.50;
                            let tri = vec![
                                center + egui::vec2(0.0, -r),
                                center + egui::vec2(r * 0.866, r * 0.55),
                                center + egui::vec2(-r * 0.866, r * 0.55),
                            ];
                            painter.add(egui::Shape::closed_line(tri, egui::Stroke::new(1.7_f32, sym_col)));
                        }
                        (ControllerStyle::PlayStation, PadButton::East) => {
                            painter.circle_stroke(
                                center,
                                radius * 0.46,
                                egui::Stroke::new(1.7_f32, sym_col),
                            );
                        }
                        (ControllerStyle::PlayStation, PadButton::South) => {
                            let d = radius * 0.38;
                            let st = egui::Stroke::new(1.8_f32, sym_col);
                            painter.line_segment([center + egui::vec2(-d, -d), center + egui::vec2(d, d)], st);
                            painter.line_segment([center + egui::vec2(d, -d), center + egui::vec2(-d, d)], st);
                        }
                        (ControllerStyle::PlayStation, PadButton::West) => {
                            let s = radius * 0.42;
                            let sq = egui::Rect::from_center_size(center, egui::vec2(s * 2.0, s * 2.0));
                            painter.rect_stroke(sq, egui::Rounding::same(1.0), egui::Stroke::new(1.7_f32, sym_col));
                        }
                        (ControllerStyle::Xbox, PadButton::Home) => {
                            let d = radius * 0.42;
                            let st = egui::Stroke::new(2.0_f32, sym_col);
                            painter.line_segment(
                                [center + egui::vec2(-d, -d * 0.85), center + egui::vec2(d, d * 0.95)],
                                st,
                            );
                            painter.line_segment(
                                [center + egui::vec2(d, -d * 0.85), center + egui::vec2(-d, d * 0.95)],
                                st,
                            );
                        }
                        (ControllerStyle::SwitchPro, PadButton::Home) => {
                            let house = vec![
                                center + egui::vec2(0.0, -5.2),
                                center + egui::vec2(5.2, -0.5),
                                center + egui::vec2(3.5, -0.5),
                                center + egui::vec2(3.5, 4.6),
                                center + egui::vec2(-3.5, 4.6),
                                center + egui::vec2(-3.5, -0.5),
                                center + egui::vec2(-5.2, -0.5),
                            ];
                            painter.add(egui::Shape::closed_line(house, egui::Stroke::new(1.5_f32, sym_col)));
                        }
                        (ControllerStyle::SwitchPro, PadButton::View) => {
                            painter.line_segment(
                                [center + egui::vec2(-4.5, 0.0), center + egui::vec2(4.5, 0.0)],
                                egui::Stroke::new(2.0_f32, sym_col),
                            );
                        }
                        (ControllerStyle::SwitchPro, PadButton::Menu) => {
                            let st = egui::Stroke::new(2.0_f32, sym_col);
                            painter.line_segment([center + egui::vec2(-4.5, 0.0), center + egui::vec2(4.5, 0.0)], st);
                            painter.line_segment([center + egui::vec2(0.0, -4.5), center + egui::vec2(0.0, 4.5)], st);
                        }
                        _ => {
                            painter.text(
                                center,
                                egui::Align2::CENTER_CENTER,
                                btn.short_label(style),
                                egui::FontId::proportional(11.0),
                                sym_col,
                            );
                        }
                    }
                };

                let draw_stick = |btn: PadButton, offset: egui::Vec2, sx: f32, sy: f32| {
                    let center = c + offset;
                    let outer_r = 22.0_f32;
                    let inner_r = 16.0_f32;
                    let is_hovered = hover_pos.map_or(false, |p| p.distance(center) <= outer_r + 2.0);
                    if is_hovered {
                        hovered_cell.set(Some(btn));
                    }
                    if let Some(pos) = click_pos {
                        if pos.distance(center) <= outer_r + 3.0 {
                            selected_cell.set(btn);
                        }
                    }
                    let selected = selected_cell.get() == btn;
                    let is_phys = live_btns[btn.as_index()];
                    painter.circle_filled(center, outer_r, egui::Color32::from_rgb(20, 24, 32));
                    painter.circle_stroke(
                        center,
                        outer_r,
                        egui::Stroke::new(
                            if selected || is_phys { 2.5_f32 } else { 1.5_f32 },
                            if is_phys {
                                egui::Color32::from_rgb(75, 235, 145)
                            } else if selected {
                                egui::Color32::from_rgb(76, 155, 255)
                            } else if is_hovered {
                                egui::Color32::from_rgb(130, 150, 185)
                            } else {
                                egui::Color32::from_rgb(65, 74, 92)
                            },
                        ),
                    );
                    // Live physical stick cap deflection!
                    let cap_center = center + egui::vec2(sx * 7.5, -sy * 7.5);
                    let cap_fill = if is_phys {
                        egui::Color32::from_rgb(42, 185, 105)
                    } else if selected {
                        egui::Color32::from_rgb(47, 118, 246)
                    } else if is_hovered {
                        egui::Color32::from_rgb(70, 78, 94)
                    } else {
                        egui::Color32::from_rgb(48, 54, 66)
                    };
                    painter.circle_filled(cap_center, inner_r, cap_fill);
                    painter.circle_stroke(
                        cap_center,
                        inner_r - 3.0,
                        egui::Stroke::new(1.0_f32, egui::Color32::from_rgba_unmultiplied(255, 255, 255, 35)),
                    );
                    painter.text(
                        cap_center,
                        egui::Align2::CENTER_CENTER,
                        btn.short_label(style),
                        egui::FontId::proportional(11.0),
                        egui::Color32::WHITE,
                    );
                };

                let draw_dpad = |offset: egui::Vec2| {
                    let dc = c + offset;
                    painter.circle_filled(dc, 25.0, egui::Color32::from_rgb(22, 26, 34));
                    painter.circle_stroke(
                        dc,
                        25.0,
                        egui::Stroke::new(1.1_f32, egui::Color32::from_rgb(56, 65, 82)),
                    );

                    if style == ControllerStyle::Xbox {
                        let mut oct = Vec::with_capacity(8);
                        for k in 0..8 {
                            let ang = (k as f32 + 0.5) * std::f32::consts::FRAC_PI_4;
                            oct.push(dc + egui::vec2(ang.cos() * 22.5, ang.sin() * 22.5));
                        }
                        painter.add(egui::Shape::convex_polygon(
                            oct,
                            egui::Color32::from_rgb(33, 38, 48),
                            egui::Stroke::new(1.3_f32, egui::Color32::from_rgb(76, 88, 110)),
                        ));
                    }

                    let dirs = [
                        (PadButton::DpadUp, egui::vec2(0.0, -1.0)),
                        (PadButton::DpadDown, egui::vec2(0.0, 1.0)),
                        (PadButton::DpadLeft, egui::vec2(-1.0, 0.0)),
                        (PadButton::DpadRight, egui::vec2(1.0, 0.0)),
                    ];

                    for (btn, dir) in dirs {
                        let perp = egui::vec2(-dir.y, dir.x);
                        let hit_center = dc + dir * 14.0;
                        let is_hovered = hover_pos.map_or(false, |p| p.distance(hit_center) <= 9.5);
                        if is_hovered {
                            hovered_cell.set(Some(btn));
                        }
                        if let Some(pos) = click_pos {
                            if pos.distance(hit_center) <= 10.5 {
                                selected_cell.set(btn);
                            }
                        }
                        let selected = selected_cell.get() == btn;
                        let is_phys = live_btns[btn.as_index()];

                        let fill = if is_phys {
                            egui::Color32::from_rgb(42, 185, 105)
                        } else if selected {
                            egui::Color32::from_rgb(47, 118, 246)
                        } else if is_hovered {
                            egui::Color32::from_rgb(70, 82, 102)
                        } else {
                            egui::Color32::from_rgb(46, 52, 65)
                        };
                        let stroke = if is_phys {
                            egui::Stroke::new(1.8_f32, egui::Color32::from_rgb(165, 255, 195))
                        } else if selected {
                            egui::Stroke::new(1.8_f32, egui::Color32::WHITE)
                        } else if is_hovered {
                            egui::Stroke::new(1.4_f32, egui::Color32::from_rgb(130, 175, 255))
                        } else {
                            egui::Stroke::new(1.2_f32, egui::Color32::from_rgb(92, 104, 126))
                        };

                        if style == ControllerStyle::PlayStation {
                            let poly = vec![
                                dc + dir * 4.8,
                                dc + dir * 11.2 + perp * 5.6,
                                dc + dir * 21.8 + perp * 5.8,
                                dc + dir * 21.8 - perp * 5.8,
                                dc + dir * 11.2 - perp * 5.6,
                            ];
                            painter.add(egui::Shape::convex_polygon(poly, fill, stroke));
                        } else {
                            let arm_center = dc + dir * 13.5;
                            let arm_size = if dir.x.abs() > 0.5 {
                                egui::vec2(15.0, 12.0)
                            } else {
                                egui::vec2(12.0, 15.0)
                            };
                            let arm_rect = egui::Rect::from_center_size(arm_center, arm_size);
                            painter.rect_filled(arm_rect, egui::Rounding::same(2.5), fill);
                            painter.rect_stroke(arm_rect, egui::Rounding::same(2.5), stroke);

                            let tip = dc + dir * 17.5;
                            let base = dc + dir * 13.0;
                            let pip = vec![tip, base + perp * 2.8, base - perp * 2.8];
                            painter.add(egui::Shape::convex_polygon(
                                pip,
                                egui::Color32::from_rgba_unmultiplied(220, 230, 248, 150),
                                egui::Stroke::NONE,
                            ));
                        }
                    }

                    if style != ControllerStyle::PlayStation {
                        painter.circle_filled(dc, 6.2, egui::Color32::from_rgb(42, 48, 60));
                    }
                };

                draw_rect_btn(PadButton::Lt, lt_off, egui::vec2(58.0, 22.0), 7.0);
                draw_rect_btn(PadButton::Lb, lb_off, egui::vec2(66.0, 18.0), 5.0);
                draw_rect_btn(PadButton::Rt, rt_off, egui::vec2(58.0, 22.0), 7.0);
                draw_rect_btn(PadButton::Rb, rb_off, egui::vec2(66.0, 18.0), 5.0);

                match style {
                    ControllerStyle::PlayStation => {
                        draw_dpad(egui::vec2(-88.0, -20.0));
                        draw_stick(PadButton::LStick, ls_off, self.live_pad.lx, self.live_pad.ly);
                        draw_stick(PadButton::RStick, rs_off, self.live_pad.rx, self.live_pad.ry);

                        let glow_outer = egui::Color32::from_rgba_unmultiplied(
                            ps_eff_rgb[0],
                            ps_eff_rgb[1],
                            ps_eff_rgb[2],
                            95,
                        );
                        let glow_core = egui::Color32::from_rgb(ps_eff_rgb[0], ps_eff_rgb[1], ps_eff_rgb[2]);
                        let tp_center = c + egui::vec2(0.0, -36.0);
                        painter.line_segment(
                            [tp_center + egui::vec2(-45.0, -18.0), tp_center + egui::vec2(-41.0, 18.0)],
                            egui::Stroke::new(6.0_f32, glow_outer),
                        );
                        painter.line_segment(
                            [tp_center + egui::vec2(45.0, -18.0), tp_center + egui::vec2(41.0, 18.0)],
                            egui::Stroke::new(6.0_f32, glow_outer),
                        );
                        painter.line_segment(
                            [tp_center + egui::vec2(-45.0, -18.0), tp_center + egui::vec2(-41.0, 18.0)],
                            egui::Stroke::new(2.2_f32, glow_core),
                        );
                        painter.line_segment(
                            [tp_center + egui::vec2(45.0, -18.0), tp_center + egui::vec2(41.0, 18.0)],
                            egui::Stroke::new(2.2_f32, glow_core),
                        );

                        draw_rect_btn(PadButton::Touchpad, egui::vec2(0.0, -36.0), egui::vec2(80.0, 38.0), 7.0);

                        let led_mask: u8 = match self.ps_fb.player_led {
                            1 => 0x04,
                            2 => 0x0A,
                            3 => 0x15,
                            4 => 0x1B,
                            5.. => 0x1F,
                            _ => 0x00,
                        };
                        for idx in 0..5u8 {
                            let x = (idx as f32 - 2.0) * 8.0;
                            let on = (led_mask & (1 << idx)) != 0;
                            let dot_col = if on {
                                egui::Color32::from_rgb(235, 245, 255)
                            } else {
                                egui::Color32::from_rgb(55, 62, 76)
                            };
                            painter.circle_filled(tp_center + egui::vec2(x, 24.0), 2.1, dot_col);
                        }

                        draw_circle_btn(PadButton::View, view_off, 10.0, egui::Color32::from_rgb(160, 175, 200));
                        draw_circle_btn(PadButton::Menu, egui::vec2(56.0, -48.0), 10.0, egui::Color32::from_rgb(160, 175, 200));
                        draw_circle_btn(PadButton::Home, egui::vec2(0.0, 18.0), 12.0, egui::Color32::from_rgb(90, 160, 245));
                    }
                    ControllerStyle::Xbox => {
                        draw_stick(PadButton::LStick, ls_off, self.live_pad.lx, self.live_pad.ly);
                        draw_dpad(egui::vec2(-50.0, 32.0));
                        draw_stick(PadButton::RStick, rs_off, self.live_pad.rx, self.live_pad.ry);

                        let g_alpha = ((self.xbox_fb.guide_led_brightness as f32 / 100.0) * 120.0) as u8;
                        if g_alpha > 4 {
                            painter.circle_filled(
                                c + egui::vec2(0.0, -40.0),
                                20.0,
                                egui::Color32::from_rgba_unmultiplied(235, 255, 240, g_alpha),
                            );
                        }
                        draw_circle_btn(PadButton::View, view_off, 12.0, egui::Color32::from_rgb(165, 175, 195));
                        draw_circle_btn(PadButton::Home, egui::vec2(0.0, -40.0), 14.0, egui::Color32::from_rgb(80, 205, 115));
                        draw_circle_btn(PadButton::Menu, egui::vec2(26.0, -16.0), 12.0, egui::Color32::from_rgb(165, 175, 195));
                    }
                    ControllerStyle::SwitchPro => {
                        draw_stick(PadButton::LStick, ls_off, self.live_pad.lx, self.live_pad.ly);
                        draw_dpad(egui::vec2(-50.0, 32.0));
                        draw_stick(PadButton::RStick, rs_off, self.live_pad.rx, self.live_pad.ry);

                        let home_off = egui::vec2(22.0, -14.0);
                        let h_alpha = ((self.switch_fb.home_led_brightness as f32 / 100.0) * 160.0) as u8;
                        if h_alpha > 4 {
                            painter.circle_stroke(
                                c + home_off,
                                15.0,
                                egui::Stroke::new(3.0_f32, egui::Color32::from_rgba_unmultiplied(70, 175, 255, h_alpha)),
                            );
                        }

                        for idx in 0..4u8 {
                            let x = (idx as f32 - 1.5) * 9.0;
                            let on = self.switch_fb.player_led > idx;
                            let dot_col = if on {
                                egui::Color32::from_rgb(95, 230, 130)
                            } else {
                                egui::Color32::from_rgb(55, 62, 76)
                            };
                            painter.circle_filled(c + egui::vec2(x, 62.0), 2.3, dot_col);
                        }

                        draw_circle_btn(PadButton::View, view_off, 10.5, egui::Color32::from_rgb(165, 175, 195));
                        draw_rect_btn(PadButton::Touchpad, egui::vec2(-22.0, -14.0), egui::vec2(20.0, 20.0), 3.5);
                        draw_circle_btn(PadButton::Home, home_off, 11.5, egui::Color32::from_rgb(225, 85, 85));
                        draw_circle_btn(PadButton::Menu, egui::vec2(34.0, -42.0), 10.5, egui::Color32::from_rgb(165, 175, 195));
                    }
                }

                for stick_off in [ls_off, rs_off] {
                    let sc = c + stick_off;
                    painter.circle_stroke(
                        sc,
                        23.5,
                        egui::Stroke::new(1.2_f32, egui::Color32::from_rgb(66, 76, 94)),
                    );
                }

                let (north_c, west_c, east_c, south_c) = match style {
                    ControllerStyle::Xbox => (
                        egui::Color32::from_rgb(245, 200, 66),
                        egui::Color32::from_rgb(76, 155, 245),
                        egui::Color32::from_rgb(235, 85, 85),
                        egui::Color32::from_rgb(80, 200, 110),
                    ),
                    ControllerStyle::PlayStation => (
                        egui::Color32::from_rgb(76, 210, 155),
                        egui::Color32::from_rgb(235, 125, 185),
                        egui::Color32::from_rgb(240, 100, 100),
                        egui::Color32::from_rgb(100, 165, 245),
                    ),
                    ControllerStyle::SwitchPro => (
                        egui::Color32::from_rgb(190, 195, 205),
                        egui::Color32::from_rgb(190, 195, 205),
                        egui::Color32::from_rgb(230, 85, 85),
                        egui::Color32::from_rgb(190, 195, 205),
                    ),
                };

                draw_circle_btn(PadButton::North, north_off, 13.5, north_c);
                draw_circle_btn(PadButton::West, west_off, 13.5, west_c);
                draw_circle_btn(PadButton::East, east_off, 13.5, east_c);
                draw_circle_btn(PadButton::South, south_off, 13.5, south_c);

                self.selected_button = selected_cell.get();

                ui.add_space(6.0);
                let preview_btn = hovered_cell.get().unwrap_or(self.selected_button);
                let summary = self.binding_summary(preview_btn, lang);
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(preview_btn.display_name(lang, style))
                            .strong()
                            .color(egui::Color32::from_rgb(120, 180, 255)),
                    );
                    ui.label("→");
                    ui.label(egui::RichText::new(summary).strong());
                });
            });

            card_frame().show(&mut columns[1], |ui| {
                let btn = self.selected_button;
                ui.horizontal(|ui| {
                    ui.heading(btn.display_name(lang, style));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let bind_btn_text = if self.listening_for_bind {
                            if lang == Language::ZhTw {
                                "🔴 偵聽中... 請按鍵 (Esc 取消)"
                            } else {
                                "🔴 Listening... Press key (Esc cancel)"
                            }
                        } else if lang == Language::ZhTw {
                            "🎯 按下任意鍵綁定"
                        } else {
                            "🎯 Press to Bind"
                        };
                        let btn_widget = if self.listening_for_bind {
                            egui::Button::new(egui::RichText::new(bind_btn_text).color(egui::Color32::WHITE))
                                .fill(egui::Color32::from_rgb(195, 55, 65))
                        } else {
                            egui::Button::new(bind_btn_text)
                        };
                        if ui.add(btn_widget).clicked() {
                            self.listening_for_bind = !self.listening_for_bind;
                            mapper_dirty = true;
                        }
                    });
                });
                ui.add_space(2.0);
                ui.separator();
                ui.add_space(4.0);

                let entry = self.bindings.entry(btn).or_insert_with(|| VisualBinding {
                    category: BindingCategory::Disabled,
                    value: String::new(),
                    turbo: false,
                    turbo_hz: 15,
                    toggle: false,
                });

                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        egui::RichText::new(if lang == Language::ZhTw {
                            "輸出類型："
                        } else {
                            "Output Type:"
                        })
                        .strong(),
                    );
                    for cat in [
                        BindingCategory::Keyboard,
                        BindingCategory::Mouse,
                        BindingCategory::Gamepad,
                        BindingCategory::Disabled,
                    ] {
                        if ui
                            .selectable_value(&mut entry.category, cat, cat.label(lang))
                            .changed()
                        {
                            mapper_dirty = true;
                        }
                    }
                });

                ui.add_space(8.0);

                if entry.category != BindingCategory::Disabled {
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(if lang == Language::ZhTw {
                                "綁定指令："
                            } else {
                                "Action:"
                            })
                            .strong(),
                        );
                        if ui
                            .add(
                                egui::TextEdit::singleline(&mut entry.value)
                                    .desired_width(ui.available_width()),
                            )
                            .changed()
                        {
                            mapper_dirty = true;
                        }
                    });

                    let quick_picks: &[&str] = match entry.category {
                        BindingCategory::Keyboard => &[
                            "Win", "Win + D", "Space", "Enter", "Esc", "PrintScreen", "WASD", "Shift", "Ctrl", "Alt + Tab", "E", "R", "F",
                        ],
                        BindingCategory::Mouse => &[
                            "Left Click", "Right Click", "Middle Click", "Cursor Move", "Scroll Wheel",
                        ],
                        BindingCategory::Gamepad => &[
                            "Xbox A", "Xbox B", "Xbox X", "Xbox Y", "Xbox LB", "Xbox RB", "Xbox LT", "Xbox RT",
                        ],
                        BindingCategory::Disabled => &[],
                    };

                    if entry.category != BindingCategory::Gamepad {
                        if is_binding_valid(entry.category.to_mapped_cat(), &entry.value) {
                            ui.colored_label(
                                egui::Color32::from_rgb(100, 225, 145),
                                if lang == Language::ZhTw {
                                    "✅ 指令有效，已即時同步至實體引擎"
                                } else {
                                    "✅ Valid & synced to live mapper"
                                },
                            );
                        } else {
                            ui.colored_label(
                                egui::Color32::from_rgb(245, 130, 115),
                                if lang == Language::ZhTw {
                                    "⚠ 無法辨識此按鍵名稱（請輸入如 A、Space、Ctrl + C 或點下方快速選取）"
                                } else {
                                    "⚠ Unrecognized key (try A, Space, Ctrl + C, or Quick Picks)"
                                },
                            );
                        }
                    }

                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new(if lang == Language::ZhTw {
                            "常用快速選取"
                        } else {
                            "Quick Picks"
                        })
                        .color(egui::Color32::from_rgb(160, 175, 200)),
                    );
                    ui.horizontal_wrapped(|ui| {
                        for &pick in quick_picks {
                            if ui.selectable_label(entry.value == pick, pick).clicked() {
                                entry.value = pick.to_string();
                                mapper_dirty = true;
                            }
                        }
                    });

                    if entry.category == BindingCategory::Gamepad {
                        ui.add_space(4.0);
                        ui.colored_label(
                            egui::Color32::from_rgb(235, 185, 90),
                            if lang == Language::ZhTw {
                                "註：虛擬手把輸出需另裝 ViGEmBus 驅動；鍵盤與滑鼠類型已直接實體生效。"
                            } else {
                                "Note: Virtual Gamepad output requires ViGEmBus; Keyboard & Mouse are live."
                            },
                        );
                    }

                    ui.add_space(8.0);
                    ui.separator();
                    ui.add_space(4.0);
                    if ui
                        .checkbox(
                            &mut entry.turbo,
                            if lang == Language::ZhTw { "啟用連發 (Turbo)" } else { "Enable Turbo" },
                        )
                        .changed()
                    {
                        mapper_dirty = true;
                    }
                    if entry.turbo
                        && ui
                            .add(
                                egui::Slider::new(&mut entry.turbo_hz, 1..=60).text(
                                    if lang == Language::ZhTw { "連發頻率 (Hz)" } else { "Turbo Rate (Hz)" },
                                ),
                            )
                            .changed()
                    {
                        mapper_dirty = true;
                    }
                    if ui
                        .checkbox(
                            &mut entry.toggle,
                            if lang == Language::ZhTw { "切換式按住 (Toggle)" } else { "Toggle Hold" },
                        )
                        .changed()
                    {
                        mapper_dirty = true;
                    }
                }

                if matches!(btn, PadButton::Lt | PadButton::Rt) {
                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(4.0);

                    if style == ControllerStyle::SwitchPro {
                        ui.colored_label(
                            egui::Color32::from_rgb(235, 185, 80),
                            if lang == Language::ZhTw {
                                "提示：Switch Pro 的 ZL / ZR 為數位微動開關，不支援線性與自適應扳機。"
                            } else {
                                "Note: Switch Pro ZL/ZR are digital switches (no analog/adaptive trigger)."
                            },
                        );
                    } else {
                        let trig = if btn == PadButton::Lt {
                            &mut self.lt_trigger
                        } else {
                            &mut self.rt_trigger
                        };

                        ui.label(
                            egui::RichText::new(if lang == Language::ZhTw {
                                "線性扳機設定 (Analog / Dual-Stage)"
                            } else {
                                "Linear Trigger (Analog / Dual-Stage)"
                            })
                            .strong()
                            .color(egui::Color32::from_rgb(120, 180, 255)),
                        );
                        if ui
                            .add(
                                egui::Slider::new(&mut trig.soft_pull_threshold, 0.05..=0.80).text(
                                    if lang == Language::ZhTw { "一段輕壓觸發點" } else { "Soft Pull" },
                                ),
                            )
                            .changed()
                        {
                            mapper_dirty = true;
                        }
                        if ui
                            .add(
                                egui::Slider::new(&mut trig.full_pull_threshold, 0.50..=1.00).text(
                                    if lang == Language::ZhTw { "二段壓底觸發點" } else { "Full Pull" },
                                ),
                            )
                            .changed()
                        {
                            mapper_dirty = true;
                        }
                        ui.horizontal(|ui| {
                            ui.label(if lang == Language::ZhTw { "二段壓底動作：" } else { "Full Pull Action:" });
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut trig.full_pull_action)
                                        .desired_width(ui.available_width()),
                                )
                                .changed()
                            {
                                mapper_dirty = true;
                            }
                        });
                        if ui
                            .checkbox(
                                &mut trig.hair_trigger,
                                if lang == Language::ZhTw { "快發模式 (Hair Trigger)" } else { "Hair Trigger Mode" },
                            )
                            .changed()
                        {
                            mapper_dirty = true;
                        }

                        if style == ControllerStyle::PlayStation {
                            ui.add_space(8.0);
                            ui.label(
                                egui::RichText::new(if lang == Language::ZhTw {
                                    "DualSense 實體自適應扳機 (即時寫入硬體)"
                                } else {
                                    "DualSense Real Adaptive Trigger"
                                })
                                .strong()
                                .color(egui::Color32::from_rgb(110, 215, 165)),
                            );
                            ui.horizontal_wrapped(|ui| {
                                for m in [
                                    AdaptiveUiMode::Off,
                                    AdaptiveUiMode::Continuous,
                                    AdaptiveUiMode::WeaponSection,
                                    AdaptiveUiMode::Vibration,
                                ] {
                                    if ui
                                        .selectable_value(&mut trig.adaptive_mode, m, m.label(lang))
                                        .changed()
                                    {
                                        trigger_changed = true;
                                    }
                                }
                            });
                            if trig.adaptive_mode != AdaptiveUiMode::Off {
                                if ui
                                    .add(
                                        egui::Slider::new(&mut trig.start_pos, 0..=255).text(
                                            if lang == Language::ZhTw { "起始位置" } else { "Start Pos" },
                                        ),
                                    )
                                    .changed()
                                {
                                    trigger_changed = true;
                                }
                                if trig.adaptive_mode == AdaptiveUiMode::WeaponSection
                                    && ui
                                        .add(
                                            egui::Slider::new(&mut trig.end_pos, 0..=255).text(
                                                if lang == Language::ZhTw { "段落結束" } else { "End Pos" },
                                            ),
                                        )
                                        .changed()
                                {
                                    trigger_changed = true;
                                }
                                if ui
                                    .add(
                                        egui::Slider::new(&mut trig.force, 0..=255).text(
                                            if lang == Language::ZhTw { "阻力 / 強度" } else { "Force" },
                                        ),
                                    )
                                    .changed()
                                {
                                    trigger_changed = true;
                                }
                                if trig.adaptive_mode == AdaptiveUiMode::Vibration
                                    && ui
                                        .add(
                                            egui::Slider::new(&mut trig.frequency, 1..=255).text(
                                                if lang == Language::ZhTw { "震動頻率 (Hz)" } else { "Frequency (Hz)" },
                                            ),
                                        )
                                        .changed()
                                {
                                    trigger_changed = true;
                                }
                            }
                        }
                    }
                }
            });
        });

        if mapper_dirty {
            self.sync_mapper_config();
        }
        if trigger_changed && self.controller_style == ControllerStyle::PlayStation {
            self.apply_hardware_feedback(rumble.left_grip, rumble.right_grip, true);
        }

        ui.add_space(10.0);
        self.draw_controller_feedback_card(ui, lang, rumble);
    }
}

impl eframe::App for CedryuAgentApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if ctx.input(|i| i.viewport().close_requested()) {
            self.mapper.shutdown();
            self.hw.stop_all_rumble();
            self.tray.take();
            std::process::exit(0);
        }

        self.init_visuals_and_fonts(ctx);
        self.poll_press_to_bind(ctx);
        self.live_pad = self.mapper.live_snapshot();

        if let Some(tray) = &self.tray {
            if let Some(cmd) = tray.poll_event() {
                match cmd {
                    TrayCommand::ShowWindow => {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    }
                    TrayCommand::ToggleMouse => {
                        self.mapping_enabled = !self.mapping_enabled;
                        self.sync_mapper_config();
                        let _ = ipc_client::send_request(
                            None,
                            &IpcRequest::new(1, IpcCommand::ToggleMouse { enabled: None }),
                        );
                    }
                    TrayCommand::ToggleLanguage => {
                        let next = self.language.toggle();
                        self.set_language(next);
                    }
                    TrayCommand::Quit => {
                        self.mapper.shutdown();
                        self.hw.stop_all_rumble();
                        self.tray.take();
                        std::process::exit(0);
                    }
                }
            }
        }

        if self.rumble_test_until.is_some() || self.live_pad.connected {
            ctx.request_repaint_after(Duration::from_millis(16));
        } else {
            ctx.request_repaint_after(Duration::from_millis(60));
        }

        let lang = self.language;

        egui::TopBottomPanel::top("top_bar")
            .frame(
                egui::Frame::none()
                    .fill(egui::Color32::from_rgb(20, 25, 35))
                    .inner_margin(egui::Margin::symmetric(14.0, 10.0))
                    .stroke(egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(38, 46, 62))),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.heading(
                        egui::RichText::new(format!("Cedryu Controller v{APP_VERSION}"))
                            .strong()
                            .color(egui::Color32::WHITE),
                    );
                    ui.separator();
                    if ui
                        .selectable_label(self.active_tab == UiTab::Layout, lang.tab_layout())
                        .clicked()
                    {
                        self.active_tab = UiTab::Layout;
                    }
                    if ui
                        .selectable_label(self.active_tab == UiTab::Basic, lang.tab_basic())
                        .clicked()
                    {
                        self.active_tab = UiTab::Basic;
                    }
                    if ui
                        .selectable_label(self.active_tab == UiTab::Expert, lang.tab_expert())
                        .clicked()
                    {
                        self.active_tab = UiTab::Expert;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui
                            .selectable_label(self.language == Language::En, "English")
                            .clicked()
                        {
                            self.set_language(Language::En);
                        }
                        if ui
                            .selectable_label(self.language == Language::ZhTw, "繁體中文")
                            .clicked()
                        {
                            self.set_language(Language::ZhTw);
                        }
                    });
                });
            });

        let lang = self.language;

        static APP_ICON_APPLIED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
        let main_hwnd = crate::app_icon::ensure_main_hwnd();
        if main_hwnd != 0 {
            APP_ICON_APPLIED.get_or_init(|| {
                crate::app_icon::apply_win32_window_icons(main_hwnd);
            });
        }
        crate::app_icon::register_egui_ctx(ctx);
        if !crate::app_icon::is_hidden_to_tray() {
            crate::app_icon::record_active_hwnd();
        }
        if ctx.input(|i| i.viewport().close_requested()) && !crate::app_icon::is_force_quit() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            crate::app_icon::hide_to_tray(ctx);
        }
        if crate::app_icon::take_restore_window() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        }
        if crate::app_icon::is_hidden_to_tray() {
            ctx.request_repaint_after(std::time::Duration::from_millis(150));
        }
        render_user_test_panel(ctx, &self.live_pad, self.controller_style, lang);
        egui::CentralPanel::default()
            .frame(
                egui::Frame::none()
                    .fill(egui::Color32::from_rgb(16, 20, 28))
                    .inner_margin(egui::Margin::same(14.0)),
            )
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    if self.active_tab == UiTab::Layout {
                        self.draw_layout_editor(ui, lang);
                        return;
                    }

                    let mut deadzone_changed = false;
                    {
                        let mut state = self.shared.lock().expect("shared view mutex");

                        card_frame().show(ui, |ui| {
                            ui.label(egui::RichText::new(lang.core_service_title()).strong().size(15.5));
                            if let Some(st) = state.daemon_status.clone() {
                                ui.label(lang.status_summary(
                                    st.mouse_enabled,
                                    &st.virtual_xbox_status,
                                    st.safe_mode,
                                    st.lock_safe_mode,
                                ));
                                if st.rescue_layer_active {
                                    ui.colored_label(
                                        egui::Color32::YELLOW,
                                        lang.rescue_layer_active(),
                                    );
                                }
                                if ui.button(lang.toggle_mouse_button()).clicked() {
                                    if let Ok(resp) = ipc_client::send_request(
                                        None,
                                        &IpcRequest::new(2, IpcCommand::ToggleMouse { enabled: None }),
                                    ) {
                                        if let IpcResult::Ok(IpcPayload::MouseToggled { mouse_enabled }) =
                                            resp.result
                                        {
                                            if let Some(s) = state.daemon_status.as_mut() {
                                                s.mouse_enabled = mouse_enabled;
                                            }
                                        }
                                    }
                                }
                                ui.separator();
                                for slot in &st.slots {
                                    let label = if slot.connected {
                                        lang.slot_connected(
                                            slot.slot + 1,
                                            slot.device_name
                                                .as_deref()
                                                .unwrap_or(lang.default_controller_name()),
                                            slot.driver
                                                .as_deref()
                                                .unwrap_or(lang.default_driver_name()),
                                        )
                                    } else {
                                        lang.slot_empty(slot.slot + 1)
                                    };
                                    ui.label(label);
                                }
                            } else {
                                let err = state
                                    .daemon_error
                                    .as_deref()
                                    .unwrap_or(lang.waiting_for_core());
                                ui.colored_label(
                                    egui::Color32::LIGHT_RED,
                                    lang.offline_status(err),
                                );
                            }
                        });

                        ui.add_space(10.0);

                        card_frame().show(ui, |ui| {
                            ui.label(egui::RichText::new(lang.profile_focus_title()).strong().size(15.5));
                            ui.label(lang.profile_label(&state.profile.name));
                            ui.label(lang.foreground_label(
                                &state.foreground.process_name,
                                &state.foreground.title,
                            ));
                            if !state.active_layers.is_empty() {
                                ui.label(lang.active_layers_label(&state.active_layers.join(", ")));
                            }
                            if let Some(msg) = &state.last_notification {
                                ui.label(lang.last_action_label(msg));
                            }
                        });

                        let untrusted = state.profile.collect_untrusted_actions();
                        let mut to_approve: Option<String> = None;
                        let mut pending_items = Vec::new();
                        for (desc, digest) in untrusted {
                            if !state.trust_store.approved_sha256.contains(&digest) {
                                pending_items.push((desc, digest));
                            }
                        }
                        if !pending_items.is_empty() {
                            ui.add_space(10.0);
                            card_frame().show(ui, |ui| {
                                ui.colored_label(egui::Color32::GOLD, lang.zero_trust_warning());
                                for (desc, digest) in pending_items {
                                    ui.horizontal(|ui| {
                                        ui.label(format!("{desc} [{:.12}...]", digest));
                                        if ui.button(lang.approve_sha256_button()).clicked() {
                                            to_approve = Some(digest);
                                        }
                                    });
                                }
                            });
                        }
                        if let Some(digest) = to_approve {
                            state.trust_store.approve(digest);
                            let trust_path = state.trust_path.clone();
                            let _ = state.trust_store.save(&trust_path);
                        }

                        if self.active_tab == UiTab::Expert {
                            ui.add_space(10.0);
                            card_frame().show(ui, |ui| {
                                ui.label(egui::RichText::new(lang.expert_deadzone_title()).strong().size(15.5));
                                ui.add_space(6.0);

                                ui.columns(2, |cols| {
                                    let inner_dz = state.profile.deadzone.inner;
                                    let anti_dz = state.profile.deadzone.anti_deadzone;
                                    let outer_ring = state.profile.deadzone.outer_ring_threshold;
                                    Self::draw_interactive_stick_curve(
                                        &mut cols[0],
                                        lang,
                                        &mut self.dragged_curve_node,
                                        inner_dz,
                                        anti_dz,
                                        outer_ring,
                                        &mut state.profile.stick_curve.nodes,
                                    );

                                    cols[0].add_space(6.0);
                                    cols[0].horizontal_wrapped(|ui| {
                                        ui.label(
                                            egui::RichText::new(if lang == Language::ZhTw { "曲線預設：" } else { "Presets:" })
                                                .color(egui::Color32::from_rgb(160, 175, 200)),
                                        );
                                        if ui.button(if lang == Language::ZhTw { "線性" } else { "Linear" }).clicked() {
                                            apply_curve_preset(&mut state.profile.stick_curve.nodes, |t| t);
                                        }
                                        if ui.button(if lang == Language::ZhTw { "精準微調" } else { "Precision" }).clicked() {
                                            apply_curve_preset(&mut state.profile.stick_curve.nodes, |t| t.powf(2.2));
                                        }
                                        if ui.button(if lang == Language::ZhTw { "敏捷加速" } else { "Aggressive" }).clicked() {
                                            apply_curve_preset(&mut state.profile.stick_curve.nodes, |t| t.powf(0.55));
                                        }
                                        if ui.button(if lang == Language::ZhTw { "S 型平衡" } else { "S-Curve" }).clicked() {
                                            apply_curve_preset(&mut state.profile.stick_curve.nodes, |t| t * t * (3.0 - 2.0 * t));
                                        }
                                    });

                                    cols[0].horizontal_wrapped(|ui| {
                                        ui.colored_label(
                                            egui::Color32::from_rgb(235, 105, 105),
                                            if lang == Language::ZhTw { "■ 內死區" } else { "■ Inner Deadzone" },
                                        );
                                        ui.colored_label(
                                            egui::Color32::from_rgb(95, 215, 145),
                                            if lang == Language::ZhTw { "■ 外環閾值" } else { "■ Outer Ring" },
                                        );
                                    });

                                    cols[1].horizontal(|ui| {
                                        ui.label(lang.shape_label());
                                        ui.selectable_value(
                                            &mut state.profile.deadzone.shape,
                                            DeadzoneShape::Radial,
                                            lang.shape_radial(),
                                        );
                                        ui.selectable_value(
                                            &mut state.profile.deadzone.shape,
                                            DeadzoneShape::Axial,
                                            lang.shape_axial(),
                                        );
                                        ui.selectable_value(
                                            &mut state.profile.deadzone.shape,
                                            DeadzoneShape::Square,
                                            lang.shape_square(),
                                        );
                                    });
                                    if cols[1]
                                        .add(
                                            egui::Slider::new(&mut state.profile.deadzone.inner, 0.0..=0.5)
                                                .text(lang.inner_deadzone()),
                                        )
                                        .changed()
                                    {
                                        deadzone_changed = true;
                                    }
                                    cols[1].add(
                                        egui::Slider::new(&mut state.profile.deadzone.anti_deadzone, 0.0..=0.4)
                                            .text(lang.anti_deadzone()),
                                    );
                                    cols[1].add(
                                        egui::Slider::new(
                                            &mut state.profile.deadzone.outer_ring_threshold,
                                            0.5..=1.0,
                                        )
                                        .text(lang.outer_ring_threshold()),
                                    );

                                    cols[1].separator();
                                    cols[1].label(lang.spline_nodes_title());
                                    for (i, node) in state.profile.stick_curve.nodes.iter_mut().enumerate() {
                                        cols[1].horizontal(|ui| {
                                            ui.label(lang.node_label(i));
                                            ui.add(
                                                egui::DragValue::new(&mut node.x)
                                                    .speed(0.01)
                                                    .range(0.0..=1.0),
                                            );
                                            ui.add(
                                                egui::DragValue::new(&mut node.y)
                                                    .speed(0.01)
                                                    .range(0.0..=1.0),
                                            );
                                        });
                                    }

                                    cols[1].separator();
                                    cols[1].checkbox(
                                        &mut state.profile.mouse_region.enabled,
                                        lang.mouse_region_enabled(),
                                    );
                                    cols[1].checkbox(&mut state.profile.gyro.enabled, lang.gyro_aim_enabled());
                                    cols[1].horizontal_wrapped(|ui| {
                                        ui.label(lang.touchpad_mode_label());
                                        ui.selectable_value(
                                            &mut state.profile.touchpad.mode,
                                            TouchpadMode::Disabled,
                                            lang.touchpad_disabled(),
                                        );
                                        ui.selectable_value(
                                            &mut state.profile.touchpad.mode,
                                            TouchpadMode::Cursor,
                                            lang.touchpad_cursor(),
                                        );
                                        ui.selectable_value(
                                            &mut state.profile.touchpad.mode,
                                            TouchpadMode::Scroll,
                                            lang.touchpad_scroll(),
                                        );
                                        ui.selectable_value(
                                            &mut state.profile.touchpad.mode,
                                            TouchpadMode::DpadRegions,
                                            lang.touchpad_dpad(),
                                        );
                                    });
                                });
                            });
                        }
                    }

                    if deadzone_changed {
                        self.sync_mapper_config();
                    }
                });
            });
    }
}

struct UserTestSandbox {
    expanded: bool,
    sandbox_text: String,
    last_key_event: Option<String>,
    left_clicks: u32,
    right_clicks: u32,
    middle_clicks: u32,
}

impl Default for UserTestSandbox {
    fn default() -> Self {
        Self {
            expanded: true,
            sandbox_text: String::new(),
            last_key_event: None,
            left_clicks: 0,
            right_clicks: 0,
            middle_clicks: 0,
        }
    }
}

fn test_sandbox_state() -> &'static std::sync::Mutex<UserTestSandbox> {
    static STATE: std::sync::OnceLock<std::sync::Mutex<UserTestSandbox>> =
        std::sync::OnceLock::new();
    STATE.get_or_init(|| std::sync::Mutex::new(UserTestSandbox::default()))
}

fn test_button_names(style: ControllerStyle, lang: Language) -> [&'static str; 18] {
    match style {
        ControllerStyle::SwitchPro => [
            "ZL",
            "L",
            "ZR",
            "R",
            "↑",
            "↓",
            "←",
            "→",
            "LS",
            "RS",
            "-",
            "Home",
            "+",
            if lang == Language::ZhTw { "Capture(截圖)" } else { "Capture" },
            "B",
            "A",
            "Y",
            "X",
        ],
        ControllerStyle::PlayStation => [
            "L2", "L1", "R2", "R1", "↑", "↓", "←", "→", "L3", "R3",
            "Create", "PS", "Options", "Touchpad", "✕", "○", "□", "△",
        ],
        ControllerStyle::Xbox => [
            "LT", "LB", "RT", "RB", "↑", "↓", "←", "→", "LS", "RS",
            "View", "Guide", "Menu", "Share", "A", "B", "X", "Y",
        ],
    }
}

fn draw_stick_radar(ui: &mut egui::Ui, label: &str, x: f32, y: f32) {
    ui.vertical(|ui| {
        ui.label(
            egui::RichText::new(format!("{label} ({x:+.2}, {y:+.2})"))
                .size(11.0)
                .color(egui::Color32::from_rgb(180, 195, 220)),
        );
        let size = 68.0;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
        let painter = ui.painter();
        let center = rect.center();
        let radius = size * 0.45;
        painter.circle_filled(center, radius, egui::Color32::from_rgb(24, 28, 38));
        painter.circle_stroke(
            center,
            radius,
            egui::Stroke::new(1.2_f32, egui::Color32::from_rgb(75, 90, 115)),
        );
        painter.line_segment(
            [
                egui::pos2(center.x - radius, center.y),
                egui::pos2(center.x + radius, center.y),
            ],
            egui::Stroke::new(0.8_f32, egui::Color32::from_rgb(50, 60, 78)),
        );
        painter.line_segment(
            [
                egui::pos2(center.x, center.y - radius),
                egui::pos2(center.x, center.y + radius),
            ],
            egui::Stroke::new(0.8_f32, egui::Color32::from_rgb(50, 60, 78)),
        );
        let dot = egui::pos2(
            center.x + x.clamp(-1.0, 1.0) * (radius - 4.0),
            center.y - y.clamp(-1.0, 1.0) * (radius - 4.0),
        );
        let active = x.abs() > 0.14 || y.abs() > 0.14;
        let dot_color = if active {
            egui::Color32::from_rgb(80, 230, 140)
        } else {
            egui::Color32::from_rgb(120, 165, 245)
        };
        painter.circle_filled(dot, 4.5, dot_color);
    });
}

fn render_user_test_panel(
    ctx: &egui::Context,
    pad: &LivePadState,
    style: ControllerStyle,
    lang: Language,
) {
    let Ok(mut st) = test_sandbox_state().lock() else {
        return;
    };

    ctx.input(|i| {
        for ev in &i.events {
            if let egui::Event::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } = ev
            {
                let mut parts = Vec::new();
                if modifiers.ctrl {
                    parts.push("Ctrl");
                }
                if modifiers.alt {
                    parts.push("Alt");
                }
                if modifiers.shift {
                    parts.push("Shift");
                }
                let kname = format!("{key:?}");
                st.last_key_event = Some(if parts.is_empty() {
                    kname
                } else {
                    format!("{} + {}", parts.join(" + "), kname)
                });
            }
        }
    });

    egui::TopBottomPanel::bottom("cedryu_user_test_panel")
        .resizable(false)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                let arrow = if st.expanded { "▼" } else { "▲" };
                let toggle_label = if lang == Language::ZhTw {
                    format!("{arrow} 🧪 使用者測試區（即時手把訊號 & 鍵鼠輸出沙盒）")
                } else {
                    format!("{arrow} 🧪 User Test Sandbox (Live Controller & KBM Output)")
                };
                if ui.button(toggle_label).clicked() {
                    st.expanded = !st.expanded;
                }
                let status_text = if pad.connected {
                    if lang == Language::ZhTw {
                        format!("● 已連線：{}", pad.source_name)
                    } else {
                        format!("● Connected: {}", pad.source_name)
                    }
                } else if lang == Language::ZhTw {
                    "○ 等待實體手把訊號".to_string()
                } else {
                    "○ Waiting for controller signal".to_string()
                };
                let status_color = if pad.connected {
                    egui::Color32::from_rgb(95, 225, 145)
                } else {
                    egui::Color32::from_rgb(235, 190, 95)
                };
                ui.colored_label(status_color, status_text);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let tray_btn_text = if lang == Language::ZhTw {
                        "📥 縮小到系統匣"
                    } else {
                        "📥 Hide to Tray"
                    };
                    if ui.button(tray_btn_text).clicked() {
                        crate::app_icon::hide_to_tray(ctx);
                    }
                });
            });

            if !st.expanded {
                return;
            }

            ui.separator();
            ui.columns(3, |cols| {
                // Column 1: Live Stick & Trigger Monitor
                cols[0].horizontal(|ui| {
                    draw_stick_radar(
                        ui,
                        if lang == Language::ZhTw { "左搖桿" } else { "Left Stick" },
                        pad.lx,
                        pad.ly,
                    );
                    ui.add_space(10.0);
                    draw_stick_radar(
                        ui,
                        if lang == Language::ZhTw { "右搖桿" } else { "Right Stick" },
                        pad.rx,
                        pad.ry,
                    );
                });
                cols[0].add_space(4.0);
                cols[0].horizontal(|ui| {
                    ui.label("LT");
                    ui.add(
                        egui::ProgressBar::new(pad.lt.clamp(0.0, 1.0))
                            .desired_width(90.0)
                            .show_percentage(),
                    );
                    ui.label("RT");
                    ui.add(
                        egui::ProgressBar::new(pad.rt.clamp(0.0, 1.0))
                            .desired_width(90.0)
                            .show_percentage(),
                    );
                });

                // Column 2: Live Physical Button State & Mouse Click Counter
                cols[1].label(
                    egui::RichText::new(if lang == Language::ZhTw {
                        "實體按下狀態"
                    } else {
                        "Live Button State"
                    })
                    .strong(),
                );
                let names = test_button_names(style, lang);
                let pressed: Vec<&str> = pad
                    .buttons
                    .iter()
                    .enumerate()
                    .filter_map(|(i, &on)| if on { Some(names[i]) } else { None })
                    .collect();
                if pressed.is_empty() {
                    cols[1].colored_label(
                        egui::Color32::from_rgb(135, 145, 165),
                        if lang == Language::ZhTw {
                            "目前無按鍵按下（按任意手把鍵測試）"
                        } else {
                            "No buttons pressed (press any controller button)"
                        },
                    );
                } else {
                    cols[1].colored_label(
                        egui::Color32::from_rgb(95, 235, 145),
                        pressed.join("  |  "),
                    );
                }
                cols[1].add_space(6.0);
                cols[1].horizontal(|ui| {
                    let click_btn = ui.add_sized(
                        [145.0, 28.0],
                        egui::Button::new(if lang == Language::ZhTw {
                            "🖱 滑鼠點擊測試區"
                        } else {
                            "🖱 Mouse Click Test"
                        }),
                    );
                    if click_btn.clicked() {
                        st.left_clicks += 1;
                    }
                    if click_btn.secondary_clicked() {
                        st.right_clicks += 1;
                    }
                    if click_btn.middle_clicked() {
                        st.middle_clicks += 1;
                    }
                    if ui
                        .button(if lang == Language::ZhTw { "歸零" } else { "Reset" })
                        .clicked()
                    {
                        st.left_clicks = 0;
                        st.right_clicks = 0;
                        st.middle_clicks = 0;
                    }
                });
                cols[1].label(if lang == Language::ZhTw {
                    format!(
                        "左鍵: {}   右鍵: {}   中鍵: {}",
                        st.left_clicks, st.right_clicks, st.middle_clicks
                    )
                } else {
                    format!(
                        "Left: {}   Right: {}   Middle: {}",
                        st.left_clicks, st.right_clicks, st.middle_clicks
                    )
                });

                // Column 3: Keyboard Output Sandbox
                cols[2].horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(if lang == Language::ZhTw {
                            "鍵盤輸出測試框"
                        } else {
                            "Keyboard Output Sandbox"
                        })
                        .strong(),
                    );
                    let key_disp = st.last_key_event.as_deref().unwrap_or(
                        if lang == Language::ZhTw { "尚無鍵盤輸入" } else { "None yet" },
                    );
                    ui.colored_label(
                        egui::Color32::from_rgb(120, 195, 255),
                        if lang == Language::ZhTw {
                            format!("最後偵測：{key_disp}")
                        } else {
                            format!("Last key: {key_disp}")
                        },
                    );
                    if ui
                        .button(if lang == Language::ZhTw { "清除" } else { "Clear" })
                        .clicked()
                    {
                        st.sandbox_text.clear();
                        st.last_key_event = None;
                    }
                });
                cols[2].add(
                    egui::TextEdit::multiline(&mut st.sandbox_text)
                        .desired_rows(3)
                        .desired_width(f32::INFINITY)
                        .hint_text(if lang == Language::ZhTw {
                            "點這裡後，直接按實體手把測試鍵盤輸入與連發..."
                        } else {
                            "Click here, then press controller buttons to test key output & turbo..."
                        }),
                );
            });
        });
}
