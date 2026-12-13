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
mod input_mapper;
mod hw_feedback;
mod engine;
mod external;
pub mod app_icon;
mod gui;
mod i18n;
mod ipc_client;
mod rhai_sandbox;
mod tray;
mod trust;
mod window_watch;

use cedryu_common::profile::ProfileDocument;
use cedryu_common::{IpcCommand, IpcPayload, IpcRequest, IpcResult, APP_VERSION};
use eframe::egui;
use engine::{ActionEngine, EngineDirective};
use gui::{AgentSharedView, CedryuAgentApp};
use i18n::Language;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tracing_subscriber::EnvFilter;
use tray::AgentTray;
use trust::TrustStore;
use window_watch::query_foreground_window;

fn install_cjk_fonts(ctx: &egui::Context) {
    #[cfg(windows)]
    const FONT_CANDIDATES: &[&str] = &[
        r"C:\Windows\Fonts\msjh.ttc",
        r"C:\Windows\Fonts\msyh.ttc",
    ];

    #[cfg(target_os = "linux")]
    const FONT_CANDIDATES: &[&str] = &[
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/noto-cjk/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJKtc-Regular.otf",
        "/usr/share/fonts/truetype/noto/NotoSansCJKtc-Regular.otf",
    ];

    #[cfg(not(any(windows, target_os = "linux")))]
    const FONT_CANDIDATES: &[&str] = &[];

    let mut fonts = egui::FontDefinitions::default();
    for path in FONT_CANDIDATES {
        if let Ok(bytes) = std::fs::read(path) {
            let key = "cjk_fallback".to_owned();
            fonts
                .font_data
                .insert(key.clone(), egui::FontData::from_owned(bytes));
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .push(key.clone());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push(key);
            ctx.set_fonts(fonts);
            tracing::info!(font_path = %path, "loaded system CJK fallback font");
            return;
        }
    }

    tracing::warn!("no system CJK font found; Chinese text may not render properly");
}

fn main() -> eframe::Result<()> {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    tracing_subscriber::fmt().with_env_filter(filter).init();

    let trust_path = TrustStore::default_path();
    let trust_store = TrustStore::load_or_default(&trust_path);
    let default_language = Language::ZhTw;

    let shared = Arc::new(Mutex::new(AgentSharedView {
        daemon_status: None,
        daemon_error: None,
        foreground: query_foreground_window(),
        profile: ProfileDocument::default(),
        trust_store,
        trust_path,
        active_layers: Vec::new(),
        last_notification: None,
    }));

    let shutdown = Arc::new(AtomicBool::new(false));
    let worker_shared = Arc::clone(&shared);
    let worker_shutdown = Arc::clone(&shutdown);

    let worker = std::thread::Builder::new()
        .name("cedryu-agent-loop".to_string())
        .spawn(move || run_background_loop(worker_shared, worker_shutdown))
        .expect("spawn agent background thread");

    let tray = AgentTray::try_create(default_language);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_icon(crate::app_icon::egui_icon_data())
            .with_title(format!("Cedryu Controller v{APP_VERSION}"))
            .with_inner_size([980.0, 680.0]),
        ..Default::default()
    };

    let gui_shared = Arc::clone(&shared);
    let res = eframe::run_native(
        "Cedryu Controller",
        options,
        Box::new(move |cc| {
            install_cjk_fonts(&cc.egui_ctx);
            Ok(Box::new(CedryuAgentApp::new(
                gui_shared,
                tray,
                default_language,
            )))
        }),
    );

    shutdown.store(true, Ordering::Release);
    std::process::exit(0);
}

fn run_background_loop(shared: Arc<Mutex<AgentSharedView>>, shutdown: Arc<AtomicBool>) {
    let mut engine = ActionEngine::new();
    let mut seq = 1u64;
    let mut last_status_poll = Instant::now() - Duration::from_secs(1);

    while !shutdown.load(Ordering::Acquire) {
        let now = Instant::now();

        // Keep heartbeat well under the 200ms core watchdog threshold.
        seq = seq.wrapping_add(1);
        let hb_res = ipc_client::send_request(None, &IpcRequest::new(seq, IpcCommand::Heartbeat));
        if let Err(err) = hb_res {
            let mut view = shared.lock().expect("shared view mutex");
            view.daemon_status = None;
            view.daemon_error = Some(err.to_string());
            std::thread::sleep(Duration::from_millis(250));
            continue;
        }

        if now.saturating_duration_since(last_status_poll) >= Duration::from_millis(250) {
            last_status_poll = now;
            seq = seq.wrapping_add(1);
            if let Ok(resp) =
                ipc_client::send_request(None, &IpcRequest::new(seq, IpcCommand::GetStatus))
            {
                if let IpcResult::Ok(IpcPayload::Status(st)) = resp.result {
                    let mut view = shared.lock().expect("shared view mutex");
                    view.daemon_status = Some(st);
                    view.daemon_error = None;
                }
            }
        }

        seq = seq.wrapping_add(1);
        let snapshot = match ipc_client::send_request(
            None,
            &IpcRequest::new(seq, IpcCommand::GetInputSnapshot { slot: 0 }),
        ) {
            Ok(resp) => match resp.result {
                IpcResult::Ok(IpcPayload::InputSnapshot { input, .. }) => input,
                _ => None,
            },
            Err(_) => None,
        };

        let fg = query_foreground_window();
        let (profile, trust, lock_safe_mode) = {
            let mut view = shared.lock().expect("shared view mutex");
            view.foreground = fg.clone();
            let locked = view
                .daemon_status
                .as_ref()
                .is_some_and(|s| s.lock_safe_mode);
            (view.profile.clone(), view.trust_store.clone(), locked)
        };

        if let Some(input) = snapshot {
            if !lock_safe_mode {
                let directives = engine.evaluate(&profile, &input, &fg, &trust, now);
                let mut view = shared.lock().expect("shared view mutex");
                view.active_layers = engine.active_layers.iter().cloned().collect();
                for d in directives {
                    match d {
                        EngineDirective::ToggleMouseMode => {
                            seq = seq.wrapping_add(1);
                            let _ = ipc_client::send_request(
                                None,
                                &IpcRequest::new(seq, IpcCommand::ToggleMouse { enabled: None }),
                            );
                        }
                        EngineDirective::Notification(msg) => {
                            view.last_notification = Some(msg);
                        }
                    }
                }
            }
        }

        std::thread::sleep(Duration::from_millis(50));
    }
}
