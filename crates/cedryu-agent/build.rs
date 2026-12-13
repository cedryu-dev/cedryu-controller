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
use std::env;
use std::fs;
use std::path::PathBuf;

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

fn render_dib_32(size: u32) -> Vec<u8> {
    let mut rgba = vec![[0u8; 4]; (size * size) as usize];
    let aa = 1.6_f32 / (size as f32);

    for y in 0..size {
        for x in 0..size {
            let u = (x as f32 + 0.5) / (size as f32);
            let v = (y as f32 + 0.5) / (size as f32);
            let mut px = [0u8, 0u8, 0u8, 0u8];

            let d_bg = sdf_rounded_box(u, v, 0.5, 0.5, 0.44, 0.44, 0.19);
            let cov_bg = 1.0 - smoothstep(-aa, aa, d_bg);
            if cov_bg > 0.0 {
                let grad = (u * 0.35 + v * 0.65).clamp(0.0, 1.0);
                let r = (18.0 + grad * 16.0) as u8;
                let g = (26.0 + grad * 24.0) as u8;
                let b = (48.0 + grad * 38.0) as u8;
                blend_over(&mut px, [r, g, b, 255], cov_bg);

                let border_band = 1.0 - smoothstep(0.0, aa * 2.2, (d_bg + 0.018).abs());
                blend_over(&mut px, [56, 189, 248, 175], border_band * cov_bg);
            }

            let d_body = sdf_rounded_box(u, v, 0.50, 0.46, 0.25, 0.135, 0.11);
            let d_lgrip = sdf_capsule(u, v, 0.31, 0.47, 0.23, 0.69, 0.088);
            let d_rgrip = sdf_capsule(u, v, 0.69, 0.47, 0.77, 0.69, 0.088);
            let d_pad = d_body.min(d_lgrip).min(d_rgrip);
            let cov_pad = 1.0 - smoothstep(-aa, aa, d_pad);
            blend_over(&mut px, [244, 247, 252, 255], cov_pad);

            let d_led = sdf_capsule(u, v, 0.44, 0.355, 0.56, 0.355, 0.013);
            let cov_led = 1.0 - smoothstep(-aa, aa, d_led);
            blend_over(&mut px, [56, 189, 248, 255], cov_led);

            let d_dp_h = sdf_rounded_box(u, v, 0.355, 0.465, 0.055, 0.019, 0.008);
            let d_dp_v = sdf_rounded_box(u, v, 0.355, 0.465, 0.019, 0.055, 0.008);
            let cov_dp = 1.0 - smoothstep(-aa, aa, d_dp_h.min(d_dp_v));
            blend_over(&mut px, [30, 41, 59, 255], cov_dp);

            let buttons: [(f32, f32, [u8; 4]); 4] = [
                (0.645, 0.415, [250, 204, 21, 255]),
                (0.695, 0.465, [244, 63, 94, 255]),
                (0.645, 0.515, [56, 189, 248, 255]),
                (0.595, 0.465, [52, 211, 153, 255]),
            ];
            for (bx, by, col) in buttons {
                let d_btn = ((u - bx).powi(2) + (v - by).powi(2)).sqrt() - 0.023;
                let cov_btn = 1.0 - smoothstep(-aa, aa, d_btn);
                blend_over(&mut px, col, cov_btn);
            }
            rgba[(y * size + x) as usize] = px;
        }
    }

    let and_stride = ((size + 31) / 32) * 4;
    let mut dib = Vec::with_capacity((40 + size * size * 4 + size * and_stride) as usize);
    // BITMAPINFOHEADER (40 bytes)
    dib.extend_from_slice(&40u32.to_le_bytes());
    dib.extend_from_slice(&(size as i32).to_le_bytes());
    dib.extend_from_slice(&((size * 2) as i32).to_le_bytes());
    dib.extend_from_slice(&1u16.to_le_bytes());
    dib.extend_from_slice(&32u16.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&((size * size * 4) as u32).to_le_bytes());
    dib.extend_from_slice(&0i32.to_le_bytes());
    dib.extend_from_slice(&0i32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());
    dib.extend_from_slice(&0u32.to_le_bytes());

    // Bottom-up BGRA pixels
    for y in (0..size).rev() {
        for x in 0..size {
            let p = rgba[(y * size + x) as usize];
            dib.extend_from_slice(&[p[2], p[1], p[0], p[3]]);
        }
    }
    // 1-bit AND mask (all zeros; alpha channel governs transparency)
    dib.resize(dib.len() + (size * and_stride) as usize, 0u8);
    dib
}

fn build_ico(entries: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let count = entries.len() as u16;
    let mut ico = Vec::new();
    ico.extend_from_slice(&0u16.to_le_bytes());
    ico.extend_from_slice(&1u16.to_le_bytes());
    ico.extend_from_slice(&count.to_le_bytes());

    let mut offset = 6u32 + (entries.len() as u32) * 16;
    for (size, dib) in entries {
        let dim = if *size >= 256 { 0u8 } else { *size as u8 };
        ico.push(dim);
        ico.push(dim);
        ico.push(0);
        ico.push(0);
        ico.extend_from_slice(&1u16.to_le_bytes());
        ico.extend_from_slice(&32u16.to_le_bytes());
        ico.extend_from_slice(&(dib.len() as u32).to_le_bytes());
        ico.extend_from_slice(&offset.to_le_bytes());
        offset += dib.len() as u32;
    }
    for (_, dib) in entries {
        ico.extend_from_slice(dib);
    }
    ico
}

fn build_win32_res(entries: &[(u32, Vec<u8>)]) -> Vec<u8> {
    let mut res = Vec::new();
    // Empty 32-byte resource header
    res.extend_from_slice(&0u32.to_le_bytes());
    res.extend_from_slice(&32u32.to_le_bytes());
    res.extend_from_slice(&[0xFF, 0xFF, 0x00, 0x00]);
    res.extend_from_slice(&[0xFF, 0xFF, 0x00, 0x00]);
    res.extend_from_slice(&0u32.to_le_bytes());
    res.extend_from_slice(&0u16.to_le_bytes());
    res.extend_from_slice(&0u16.to_le_bytes());
    res.extend_from_slice(&0u32.to_le_bytes());
    res.extend_from_slice(&0u32.to_le_bytes());

    for (idx, (_, dib)) in entries.iter().enumerate() {
        let id = (idx + 1) as u16;
        res.extend_from_slice(&(dib.len() as u32).to_le_bytes());
        res.extend_from_slice(&32u32.to_le_bytes());
        res.extend_from_slice(&[0xFF, 0xFF, 0x03, 0x00]); // RT_ICON = 3
        res.extend_from_slice(&[0xFF, 0xFF]);
        res.extend_from_slice(&id.to_le_bytes());
        res.extend_from_slice(&0u32.to_le_bytes());
        res.extend_from_slice(&0x1010u16.to_le_bytes());
        res.extend_from_slice(&0x0409u16.to_le_bytes());
        res.extend_from_slice(&0u32.to_le_bytes());
        res.extend_from_slice(&0u32.to_le_bytes());
        res.extend_from_slice(dib);
        while res.len() % 4 != 0 {
            res.push(0);
        }
    }

    let mut grp = Vec::new();
    grp.extend_from_slice(&0u16.to_le_bytes());
    grp.extend_from_slice(&1u16.to_le_bytes());
    grp.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    for (idx, (size, dib)) in entries.iter().enumerate() {
        let dim = if *size >= 256 { 0u8 } else { *size as u8 };
        grp.push(dim);
        grp.push(dim);
        grp.push(0);
        grp.push(0);
        grp.extend_from_slice(&1u16.to_le_bytes());
        grp.extend_from_slice(&32u16.to_le_bytes());
        grp.extend_from_slice(&(dib.len() as u32).to_le_bytes());
        grp.extend_from_slice(&((idx + 1) as u16).to_le_bytes());
    }

    res.extend_from_slice(&(grp.len() as u32).to_le_bytes());
    res.extend_from_slice(&32u32.to_le_bytes());
    res.extend_from_slice(&[0xFF, 0xFF, 0x0E, 0x00]); // RT_GROUP_ICON = 14
    res.extend_from_slice(&[0xFF, 0xFF, 0x01, 0x00]); // Group ID = 1
    res.extend_from_slice(&0u32.to_le_bytes());
    res.extend_from_slice(&0x1030u16.to_le_bytes());
    res.extend_from_slice(&0x0409u16.to_le_bytes());
    res.extend_from_slice(&0u32.to_le_bytes());
    res.extend_from_slice(&0u32.to_le_bytes());
    res.extend_from_slice(&grp);
    while res.len() % 4 != 0 {
        res.push(0);
    }
    res
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");

    let sizes = [16u32, 32, 48, 128];
    let entries: Vec<(u32, Vec<u8>)> = sizes.iter().map(|&s| (s, render_dib_32(s))).collect();

    if let Ok(manifest_dir) = env::var("CARGO_MANIFEST_DIR") {
        let workspace_assets = PathBuf::from(&manifest_dir).join("..").join("..").join("assets");
        let _ = fs::create_dir_all(&workspace_assets);
        let _ = fs::write(workspace_assets.join("icon.ico"), build_ico(&entries));
        let desktop_entry = "[Desktop Entry]\nType=Application\nName=Cedryu Controller\nComment=Cross-platform Gamepad Mapper\nExec=cedryu-agent\nIcon=cedryu-controller\nTerminal=false\nCategories=Utility;Game;\n";
        let _ = fs::write(workspace_assets.join("cedryu-controller.desktop"), desktop_entry);
    }

    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows")
        && env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc")
    {
        if let Ok(out_dir) = env::var("OUT_DIR") {
            let res_path = PathBuf::from(out_dir).join("cedryu_app_icon.res");
            if fs::write(&res_path, build_win32_res(&entries)).is_ok() {
                println!("cargo:rustc-link-arg-bins={}", res_path.display());
            }
        }
    }
}