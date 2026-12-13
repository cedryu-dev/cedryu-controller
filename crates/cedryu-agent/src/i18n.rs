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
use cedryu_common::VirtualOutputStatus;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Language {
    #[default]
    ZhTw,
    En,
}

impl Language {
    pub fn toggle(self) -> Self {
        match self {
            Self::ZhTw => Self::En,
            Self::En => Self::ZhTw,
        }
    }

    pub fn on_off(self, value: bool) -> &'static str {
        match (self, value) {
            (Self::ZhTw, true) => "開啟",
            (Self::ZhTw, false) => "關閉",
            (Self::En, true) => "On",
            (Self::En, false) => "Off",
        }
    }

    pub fn tab_basic(self) -> &'static str {
        match self {
            Self::ZhTw => "基本狀態",
            Self::En => "Basic",
        }
    }

    pub fn tab_layout(self) -> &'static str {
        match self {
            Self::ZhTw => "手把配置",
            Self::En => "Controller Layout",
        }
    }

    pub fn tab_expert(self) -> &'static str {
        match self {
            Self::ZhTw => "進階曲線",
            Self::En => "Expert",
        }
    }

    pub fn core_service_title(self) -> &'static str {
        match self {
            Self::ZhTw => "核心服務",
            Self::En => "Core Service",
        }
    }

    pub fn virtual_xbox_status(self, status: &VirtualOutputStatus) -> String {
        match (self, status) {
            (Self::ZhTw, VirtualOutputStatus::Active) => "啟用中".to_string(),
            (Self::ZhTw, VirtualOutputStatus::Disabled) => "已停用".to_string(),
            (Self::ZhTw, VirtualOutputStatus::FallbackDisabled { reason }) => {
                format!("降級停用 ({reason})")
            }
            (Self::En, VirtualOutputStatus::Active) => "Active".to_string(),
            (Self::En, VirtualOutputStatus::Disabled) => "Disabled".to_string(),
            (Self::En, VirtualOutputStatus::FallbackDisabled { reason }) => {
                format!("Fallback Disabled ({reason})")
            }
        }
    }

    pub fn status_summary(
        self,
        mouse_enabled: bool,
        virtual_xbox_status: &VirtualOutputStatus,
        safe_mode: bool,
        lock_safe_mode: bool,
    ) -> String {
        let xbox = self.virtual_xbox_status(virtual_xbox_status);
        match self {
            Self::ZhTw => format!(
                "已連線 | 滑鼠：{} | 虛擬 Xbox：{} | 安全模式：{} | 鎖定/UAC 模式：{}",
                self.on_off(mouse_enabled),
                xbox,
                self.on_off(safe_mode),
                self.on_off(lock_safe_mode)
            ),
            Self::En => format!(
                "Connected | Mouse: {} | Virtual Xbox: {} | Safe Mode: {} | Lock/UAC Mode: {}",
                self.on_off(mouse_enabled),
                xbox,
                self.on_off(safe_mode),
                self.on_off(lock_safe_mode)
            ),
        }
    }

    pub fn rescue_layer_active(self) -> &'static str {
        match self {
            Self::ZhTw => "Home 救援層作用中（Alt+Tab / 工作管理員 / 音量 / 螢幕小鍵盤）",
            Self::En => "Home Rescue Layer Active (Alt+Tab / TaskMgr / Volume / OSK)",
        }
    }

    pub fn toggle_mouse_button(self) -> &'static str {
        match self {
            Self::ZhTw => "切換滑鼠模式",
            Self::En => "Toggle Mouse Mode",
        }
    }

    pub fn slot_connected(self, slot_num: u8, name: &str, driver: &str) -> String {
        match self {
            Self::ZhTw => format!("插槽 {slot_num}：{name} [{driver}]"),
            Self::En => format!("Slot {slot_num}: {name} [{driver}]"),
        }
    }

    pub fn slot_empty(self, slot_num: u8) -> String {
        match self {
            Self::ZhTw => format!("插槽 {slot_num}：空"),
            Self::En => format!("Slot {slot_num}: empty"),
        }
    }

    pub fn default_controller_name(self) -> &'static str {
        match self {
            Self::ZhTw => "控制器",
            Self::En => "Controller",
        }
    }

    pub fn default_driver_name(self) -> &'static str {
        match self {
            Self::ZhTw => "通用",
            Self::En => "generic",
        }
    }

    pub fn waiting_for_core(self) -> &'static str {
        match self {
            Self::ZhTw => "等待 cedryu-core 啟動中...",
            Self::En => "waiting for cedryu-core...",
        }
    }

    pub fn offline_status(self, err: &str) -> String {
        match self {
            Self::ZhTw => format!("離線：{err}"),
            Self::En => format!("Offline: {err}"),
        }
    }

    pub fn profile_focus_title(self) -> &'static str {
        match self {
            Self::ZhTw => "目前設定檔與前景視窗",
            Self::En => "Active Profile & Focus",
        }
    }

    pub fn profile_label(self, name: &str) -> String {
        match self {
            Self::ZhTw => format!("設定檔：{name}"),
            Self::En => format!("Profile: {name}"),
        }
    }

    pub fn foreground_label(self, process: &str, title: &str) -> String {
        match self {
            Self::ZhTw => format!("前景視窗：{process} ({title})"),
            Self::En => format!("Foreground Window: {process} ({title})"),
        }
    }

    pub fn active_layers_label(self, layers: &str) -> String {
        match self {
            Self::ZhTw => format!("啟用圖層：{layers}"),
            Self::En => format!("Active Layers: {layers}"),
        }
    }

    pub fn last_action_label(self, msg: &str) -> String {
        match self {
            Self::ZhTw => format!("最近動作：{msg}"),
            Self::En => format!("Last Action: {msg}"),
        }
    }

    pub fn zero_trust_warning(self) -> &'static str {
        match self {
            Self::ZhTw => "零信任閘道：未核准的 ShellExec / Webhook / .rhai 動作已預設停用",
            Self::En => "Zero-Trust Gate: Unapproved ShellExec / Webhook / .rhai actions are disabled",
        }
    }

    pub fn approve_sha256_button(self) -> &'static str {
        match self {
            Self::ZhTw => "核准 SHA-256",
            Self::En => "Approve SHA-256",
        }
    }

    pub fn expert_deadzone_title(self) -> &'static str {
        match self {
            Self::ZhTw => "進階：死區與曲線",
            Self::En => "Expert: Deadzones & Curves",
        }
    }

    pub fn shape_label(self) -> &'static str {
        match self {
            Self::ZhTw => "形狀：",
            Self::En => "Shape:",
        }
    }

    pub fn shape_radial(self) -> &'static str {
        match self {
            Self::ZhTw => "圓形",
            Self::En => "Radial",
        }
    }

    pub fn shape_axial(self) -> &'static str {
        match self {
            Self::ZhTw => "軸向",
            Self::En => "Axial",
        }
    }

    pub fn shape_square(self) -> &'static str {
        match self {
            Self::ZhTw => "方形",
            Self::En => "Square",
        }
    }

    pub fn inner_deadzone(self) -> &'static str {
        match self {
            Self::ZhTw => "內死區",
            Self::En => "Inner Deadzone",
        }
    }

    pub fn anti_deadzone(self) -> &'static str {
        match self {
            Self::ZhTw => "反死區",
            Self::En => "Anti-Deadzone",
        }
    }

    pub fn outer_ring_threshold(self) -> &'static str {
        match self {
            Self::ZhTw => "外環閾值",
            Self::En => "Outer Ring Threshold",
        }
    }

    pub fn spline_nodes_title(self) -> &'static str {
        match self {
            Self::ZhTw => "多節點樣條曲線節點：",
            Self::En => "Multi-node Spline Curve Nodes:",
        }
    }

    pub fn node_label(self, idx: usize) -> String {
        match self {
            Self::ZhTw => format!("節點 {idx}："),
            Self::En => format!("Node {idx}:"),
        }
    }

    pub fn mouse_region_enabled(self) -> &'static str {
        match self {
            Self::ZhTw => "啟用滑鼠區域",
            Self::En => "Mouse Region Enabled",
        }
    }

    pub fn gyro_aim_enabled(self) -> &'static str {
        match self {
            Self::ZhTw => "啟用陀螺儀瞄準",
            Self::En => "Gyro Aim Enabled",
        }
    }

    pub fn touchpad_mode_label(self) -> &'static str {
        match self {
            Self::ZhTw => "觸控板模式：",
            Self::En => "Touchpad Mode:",
        }
    }

    pub fn touchpad_disabled(self) -> &'static str {
        match self {
            Self::ZhTw => "停用",
            Self::En => "Disabled",
        }
    }

    pub fn touchpad_cursor(self) -> &'static str {
        match self {
            Self::ZhTw => "游標",
            Self::En => "Cursor",
        }
    }

    pub fn touchpad_scroll(self) -> &'static str {
        match self {
            Self::ZhTw => "滾動",
            Self::En => "Scroll",
        }
    }

    pub fn touchpad_dpad(self) -> &'static str {
        match self {
            Self::ZhTw => "方向鍵",
            Self::En => "D-Pad",
        }
    }

    pub fn tray_show(self) -> &'static str {
        match self {
            Self::ZhTw => "顯示 Cedryu Controller",
            Self::En => "Show Cedryu Controller",
        }
    }

    pub fn tray_toggle_mouse(self) -> &'static str {
        match self {
            Self::ZhTw => "切換滑鼠模式",
            Self::En => "Toggle Mouse Mode",
        }
    }

    pub fn tray_toggle_language(self) -> &'static str {
        match self {
            Self::ZhTw => "語系切換：English",
            Self::En => "Language: 繁體中文",
        }
    }

    pub fn tray_quit(self) -> &'static str {
        match self {
            Self::ZhTw => "結束代理程式",
            Self::En => "Quit Agent",
        }
    }

    pub fn tray_tooltip(self, version: &str) -> String {
        match self {
            Self::ZhTw => format!("Cedryu Controller 控制器 v{version}"),
            Self::En => format!("Cedryu Controller v{version}"),
        }
    }
}