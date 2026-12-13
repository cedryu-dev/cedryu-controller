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
use super::driver::MICROSOFT_VID;

/// Self-loop prevention: prevents cedryu-core from opening its own virtual ViGEmBus / uinput devices.
pub fn is_self_loop_device(vid: u16, pid: u16, device_path: &str, product_name: &str) -> bool {
    let path_lower = device_path.to_ascii_lowercase();
    let name_lower = product_name.to_ascii_lowercase();

    if name_lower.contains("cedryu virtual")
        || name_lower.contains("vigem")
        || path_lower.contains("vigem")
        || path_lower.contains("root#system")
        || path_lower.contains(r"root\system")
    {
        return true;
    }

    // Virtual Xbox 360 device emulated by ViGEmBus / uinput when path indicates virtual bus
    if vid == MICROSOFT_VID
        && pid == 0x028E
        && (path_lower.contains("xvdd")
            || path_lower.contains("vbus")
            || name_lower == "microsoft x-box 360 pad")
    {
        return true;
    }

    false
}
