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
use crate::i18n::Language;
use cedryu_common::APP_VERSION;
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

pub struct AgentTray {
    tray: TrayIcon,
    show_item: MenuItem,
    toggle_item: MenuItem,
    language_item: MenuItem,
    quit_item: MenuItem,
    pub show_id: MenuId,
    pub toggle_mouse_id: MenuId,
    pub toggle_language_id: MenuId,
    pub quit_id: MenuId,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayCommand {
    ShowWindow,
    ToggleMouse,
    ToggleLanguage,
    Quit,
}

impl AgentTray {
    pub fn try_create(language: Language) -> Option<Self> {
        let show_item = MenuItem::new(language.tray_show(), true, None);
        let toggle_item = MenuItem::new(language.tray_toggle_mouse(), true, None);
        let language_item = MenuItem::new(language.tray_toggle_language(), true, None);
        let quit_item = MenuItem::new(language.tray_quit(), true, None);

        let show_id = show_item.id().clone();
        let toggle_mouse_id = toggle_item.id().clone();
        let toggle_language_id = language_item.id().clone();
        let quit_id = quit_item.id().clone();

        let menu = Menu::new();
        let _ = menu.append(&show_item);
        let _ = menu.append(&toggle_item);
        let _ = menu.append(&language_item);
        let _ = menu.append(&quit_item);

        // 16x16 solid indigo/cyan emblem icon (RGBA)
        let mut rgba = Vec::with_capacity(16 * 16 * 4);
        for y in 0..16u32 {
            for x in 0..16u32 {
                let dx = x as i32 - 8;
                let dy = y as i32 - 8;
                let inside = dx * dx + dy * dy <= 42;
                if inside {
                    rgba.extend_from_slice(&[64, 160, 255, 255]);
                } else {
                    rgba.extend_from_slice(&[24, 28, 42, 255]);
                }
            }
        }
        let icon = tray_icon::Icon::from_rgba(crate::app_icon::render_rgba(32), 32, 32).ok()?;

        let tray = { spawn_tray_event_watcher(); TrayIconBuilder::new() }
            .with_menu(Box::new(menu))
            .with_tooltip(language.tray_tooltip(APP_VERSION))
            .with_icon(icon)
            .build()
            .ok()?;

        Some(Self {
            tray,
            show_item,
            toggle_item,
            language_item,
            quit_item,
            show_id,
            toggle_mouse_id,
            toggle_language_id,
            quit_id,
        })
    }

    pub fn set_language(&self, language: Language) {
        self.show_item.set_text(language.tray_show());
        self.toggle_item.set_text(language.tray_toggle_mouse());
        self.language_item.set_text(language.tray_toggle_language());
        self.quit_item.set_text(language.tray_quit());
        let _ = self
            .tray
            .set_tooltip(Some(language.tray_tooltip(APP_VERSION)));
    }

    pub fn poll_event(&self) -> Option<TrayCommand> {
        let Ok(event) = MenuEvent::receiver().try_recv() else {
            return None;
        };
        if event.id == self.show_id {
            Some(TrayCommand::ShowWindow)
        } else if event.id == self.toggle_mouse_id {
            Some(TrayCommand::ToggleMouse)
        } else if event.id == self.toggle_language_id {
            Some(TrayCommand::ToggleLanguage)
        } else if event.id == self.quit_id {
            Some(TrayCommand::Quit)
        } else {
            None
        }
    }
}


fn spawn_tray_event_watcher() {
    static STARTED: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    STARTED.get_or_init(|| {
        std::thread::spawn(|| loop {
            while let Ok(ev) = tray_icon::TrayIconEvent::receiver().try_recv() {
                let dbg = format!("{ev:?}");
                if dbg.contains("Click") && dbg.contains("Left") && !dbg.contains("Down") {
                    crate::app_icon::restore_from_tray();
                }
            }
            while let Ok(ev) = tray_icon::menu::MenuEvent::receiver().try_recv() {
                let id_str = format!("{:?}", ev.id).to_ascii_lowercase();
                if id_str.contains("quit") || id_str.contains("exit") {
                    crate::app_icon::request_force_quit();
                    crate::app_icon::restore_from_tray();
                } else {
                    crate::app_icon::restore_from_tray();
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        });
    });
}