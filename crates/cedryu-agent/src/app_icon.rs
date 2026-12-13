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
use eframe::egui;

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn sdf_rounded_box(px: f32, py: f32, cx: f32, cy: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - hx + r;
    let qy = (py - cy).abs() - hy + r;
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

fn sdf_capsule(px: f32, py: f32, ax: f32, ay: f32, bx: f32, by: f32, r: f32) -> f32 {
    let pax = px - ax;
    let pay = py - ay;
    let bax = bx - ax;
    let bay = by - ay;
    let denom = (bax * bax + bay * bay).max(1e-6);
    let h = ((pax * bax + pay * bay) / denom).clamp(0.0, 1.0);
    let dx = pax - bax * h;
    let dy = pay - bay * h;
    (dx * dx + dy * dy).sqrt() - r
}

fn blend_over(dst: &mut [u8; 4], src: [u8; 4], coverage: f32) {
    let a = (src[3] as f32 / 255.0) * coverage.clamp(0.0, 1.0);
    if a <= 0.001 {
        return;
    }
    let inv = 1.0 - a;
    dst[0] = (src[0] as f32 * a + dst[0] as f32 * inv).round() as u8;
    dst[1] = (src[1] as f32 * a + dst[1] as f32 * inv).round() as u8;
    dst[2] = (src[2] as f32 * a + dst[2] as f32 * inv).round() as u8;
    dst[3] = ((a + (dst[3] as f32 / 255.0) * inv) * 255.0).round() as u8;
}

pub fn render_rgba(size: u32) -> Vec<u8> {
    let mut out = vec![0u8; (size * size * 4) as usize];
    let aa = 1.6_f32 / (size as f32);

    for y in 0..size {
        for x in 0..size {
            let u = (x as f32 + 0.5) / (size as f32);
            let v = (y as f32 + 0.5) / (size as f32);
            let mut px = [0u8, 0u8, 0u8, 0u8];

            // 1) Squircle badge background
            let d_bg = sdf_rounded_box(u, v, 0.5, 0.5, 0.44, 0.44, 0.19);
            let cov_bg = 1.0 - smoothstep(-aa, aa, d_bg);
            if cov_bg > 0.0 {
                let grad = (u * 0.35 + v * 0.65).clamp(0.0, 1.0);
                let r = (18.0 + grad * 16.0) as u8;
                let g = (26.0 + grad * 24.0) as u8;
                let b = (48.0 + grad * 38.0) as u8;
                blend_over(&mut px, [r, g, b, 255], cov_bg);

                // Subtle cyan inner border glow
                let border_band = 1.0 - smoothstep(0.0, aa * 2.2, (d_bg + 0.018).abs());
                blend_over(&mut px, [56, 189, 248, 175], border_band * cov_bg);
            }

            // 2) Modern controller silhouette (body + angled ergonomic grips)
            let d_body = sdf_rounded_box(u, v, 0.50, 0.46, 0.25, 0.135, 0.11);
            let d_lgrip = sdf_capsule(u, v, 0.31, 0.47, 0.23, 0.69, 0.088);
            let d_rgrip = sdf_capsule(u, v, 0.69, 0.47, 0.77, 0.69, 0.088);
            let d_pad = d_body.min(d_lgrip).min(d_rgrip);
            let cov_pad = 1.0 - smoothstep(-aa, aa, d_pad);
            blend_over(&mut px, [244, 247, 252, 255], cov_pad);

            // 3) Top lightbar accent
            let d_led = sdf_capsule(u, v, 0.44, 0.355, 0.56, 0.355, 0.013);
            let cov_led = 1.0 - smoothstep(-aa, aa, d_led);
            blend_over(&mut px, [56, 189, 248, 255], cov_led);

            // 4) Left D-Pad cross
            let d_dp_h = sdf_rounded_box(u, v, 0.355, 0.465, 0.055, 0.019, 0.008);
            let d_dp_v = sdf_rounded_box(u, v, 0.355, 0.465, 0.019, 0.055, 0.008);
            let cov_dp = 1.0 - smoothstep(-aa, aa, d_dp_h.min(d_dp_v));
            blend_over(&mut px, [30, 41, 59, 255], cov_dp);

            // 5) Right 4 face buttons (North/East/South/West)
            let buttons: [(f32, f32, [u8; 4]); 4] = [
                (0.645, 0.415, [250, 204, 21, 255]), // Top (Yellow)
                (0.695, 0.465, [244, 63, 94, 255]),  // Right (Coral Red)
                (0.645, 0.515, [56, 189, 248, 255]), // Bottom (Sky Blue)
                (0.595, 0.465, [52, 211, 153, 255]), // Left (Emerald)
            ];
            for (bx, by, col) in buttons {
                let d_btn = ((u - bx).powi(2) + (v - by).powi(2)).sqrt() - 0.023;
                let cov_btn = 1.0 - smoothstep(-aa, aa, d_btn);
                blend_over(&mut px, col, cov_btn);
            }

            let idx = ((y * size + x) * 4) as usize;
            out[idx..idx + 4].copy_from_slice(&px);
        }
    }
    out
}

pub fn egui_icon_data() -> egui::IconData {
    let size = 64u32;
    egui::IconData {
        rgba: render_rgba(size),
        width: size,
        height: size,
    }
}
#[cfg(windows)]
pub fn win32_hicon(size: u32) -> isize {
    #[link(name = "user32")]
    extern "system" {
        fn CreateIcon(
            h_instance: isize,
            n_width: i32,
            n_height: i32,
            c_planes: u8,
            c_bits_pixel: u8,
            lpb_and_bits: *const u8,
            lpb_xor_bits: *const u8,
        ) -> isize;
    }

    let rgba = render_rgba(size);
    let mut bgra = Vec::with_capacity(rgba.len());
    for px in rgba.chunks_exact(4) {
        bgra.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
    }
    let and_stride = ((size + 31) / 32) * 4;
    let and_mask = vec![0u8; (size * and_stride) as usize];
    unsafe {
        CreateIcon(
            0,
            size as i32,
            size as i32,
            1,
            32,
            and_mask.as_ptr(),
            bgra.as_ptr(),
        )
    }
}

use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::OnceLock;

static FORCE_QUIT: AtomicBool = AtomicBool::new(false);
static RESTORE_WINDOW: AtomicBool = AtomicBool::new(false);
static HIDDEN_TO_TRAY: AtomicBool = AtomicBool::new(false);
static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);
static EGUI_CTX: OnceLock<egui::Context> = OnceLock::new();

pub fn register_egui_ctx(ctx: &egui::Context) {
    let _ = EGUI_CTX.set(ctx.clone());
}

pub fn request_force_quit() {
    FORCE_QUIT.store(true, Ordering::SeqCst);
}

pub fn is_force_quit() -> bool {
    FORCE_QUIT.load(Ordering::SeqCst)
}

pub fn set_hidden_to_tray(hidden: bool) {
    HIDDEN_TO_TRAY.store(hidden, Ordering::SeqCst);
}

pub fn is_hidden_to_tray() -> bool {
    HIDDEN_TO_TRAY.load(Ordering::SeqCst)
}

pub fn request_restore_window() {
    RESTORE_WINDOW.store(true, Ordering::SeqCst);
}

pub fn take_restore_window() -> bool {
    RESTORE_WINDOW.swap(false, Ordering::SeqCst)
}

pub fn ensure_main_hwnd() -> isize {
    #[cfg(windows)]
    {
        let existing = MAIN_HWND.load(Ordering::SeqCst);
        if existing != 0 {
            return existing;
        }

        #[link(name = "kernel32")]
        extern "system" {
            fn GetCurrentProcessId() -> u32;
        }
        #[link(name = "user32")]
        extern "system" {
            fn EnumWindows(
                lp_enum_func: unsafe extern "system" fn(isize, isize) -> i32,
                l_param: isize,
            ) -> i32;
            fn GetWindowThreadProcessId(h_wnd: isize, lpdw_process_id: *mut u32) -> u32;
            fn GetWindow(h_wnd: isize, u_cmd: u32) -> isize;
            fn GetWindowTextLengthW(h_wnd: isize) -> i32;
        }

        #[repr(C)]
        struct SearchCtx {
            target_pid: u32,
            found_hwnd: isize,
        }

        unsafe extern "system" fn enum_proc(hwnd: isize, lparam: isize) -> i32 {
            let ctx = &mut *(lparam as *mut SearchCtx);
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, &mut pid);
            if pid == ctx.target_pid && GetWindow(hwnd, 4) == 0 && GetWindowTextLengthW(hwnd) > 0 {
                ctx.found_hwnd = hwnd;
                return 0;
            }
            1
        }

        let mut search = SearchCtx {
            target_pid: unsafe { GetCurrentProcessId() },
            found_hwnd: 0,
        };
        unsafe {
            EnumWindows(enum_proc, &mut search as *mut SearchCtx as isize);
        }
        if search.found_hwnd != 0 {
            MAIN_HWND.store(search.found_hwnd, Ordering::SeqCst);
        }
        return search.found_hwnd;
    }
    #[cfg(not(windows))]
    {
        0
    }
}

pub fn record_active_hwnd() {
    let _ = ensure_main_hwnd();
}

pub fn hide_to_tray(ctx: &egui::Context) {
    let hwnd = ensure_main_hwnd();
    set_hidden_to_tray(true);
    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
    #[cfg(windows)]
    if hwnd != 0 {
        #[link(name = "user32")]
        extern "system" {
            fn ShowWindow(h_wnd: isize, n_cmd_show: i32) -> i32;
        }
        unsafe {
            let _ = ShowWindow(hwnd, 0); // SW_HIDE
        }
    }
}

pub fn restore_from_tray() {
    set_hidden_to_tray(false);
    request_restore_window();
    let hwnd = ensure_main_hwnd();

    #[cfg(windows)]
    if hwnd != 0 {
        #[link(name = "user32")]
        extern "system" {
            fn ShowWindow(h_wnd: isize, n_cmd_show: i32) -> i32;
            fn SetForegroundWindow(h_wnd: isize) -> i32;
            fn BringWindowToTop(h_wnd: isize) -> i32;
        }
        unsafe {
            let _ = ShowWindow(hwnd, 5); // SW_SHOW
            let _ = ShowWindow(hwnd, 9); // SW_RESTORE
            let _ = BringWindowToTop(hwnd);
            let _ = SetForegroundWindow(hwnd);
        }
    }

    if let Some(ctx) = EGUI_CTX.get() {
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.request_repaint();
    }
}

pub fn restore_saved_window() {
    restore_from_tray();
}
pub fn apply_win32_window_icons(hwnd: isize) {
    #[cfg(windows)]
    if hwnd != 0 {
        #[link(name = "user32")]
        extern "system" {
            fn SendMessageW(h_wnd: isize, msg: u32, w_param: usize, l_param: isize) -> isize;
            #[cfg(target_pointer_width = "64")]
            fn SetClassLongPtrW(h_wnd: isize, n_index: i32, dw_new_long: isize) -> usize;
            #[cfg(target_pointer_width = "32")]
            fn SetClassLongW(h_wnd: isize, n_index: i32, dw_new_long: i32) -> u32;
        }
        const WM_SETICON: u32 = 0x0080;
        const GCLP_HICON: i32 = -14;
        const GCLP_HICONSM: i32 = -34;
        let small = win32_hicon(16);
        let big = win32_hicon(32);
        unsafe {
            let _ = SendMessageW(hwnd, WM_SETICON, 0, small);
            let _ = SendMessageW(hwnd, WM_SETICON, 1, big);
            #[cfg(target_pointer_width = "64")]
            {
                let _ = SetClassLongPtrW(hwnd, GCLP_HICON, big);
                let _ = SetClassLongPtrW(hwnd, GCLP_HICONSM, small);
            }
            #[cfg(target_pointer_width = "32")]
            {
                let _ = SetClassLongW(hwnd, GCLP_HICON, big as i32);
                let _ = SetClassLongW(hwnd, GCLP_HICONSM, small as i32);
            }
        }
    }
}