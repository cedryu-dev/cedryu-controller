# Cedryu Controller v0.1.0 Engineering Spec (GNU GPL-3.0)

## 1. Architecture & Workspace (Rust, Win10/11 & Linux X11/Wayland)
- **Version**: Workspace & all crates, PE metadata, MSI, and WinGet manifests MUST use `version = "0.1.0"`.
- `cedryu-common`: Canonical Input Model (`South/East/West/North`, `L1/R1/L2/R2/L3/R3`, `Select/Start/Home/Share`, Sticks, Gyro, Touchpad, Capabilities), Versioned IPC Protocol, Composable Mixin Config Schema.
- `cedryu-core`: Privileged background service. Hardware I/O, virtual mouse/keyboard/Xbox/DS4 output, watchdog, Panic Combo, Lock-screen Safe Mode.
- `cedryu-agent`: Unprivileged user-space app. Progressive-disclosure GUI (Basic/Expert), System Tray, Action Engine, Window Focus watcher, Sandboxed Rhai script engine, External Actions.
- `cedryu-ctl`: Minimal CLI controlling daemon via IPC.

## 2. Non-Negotiable Security & Anti-AV Redlines
- **Privilege Separation**: `cedryu-core` MUST have zero network, zero shell execution, zero scripting, and MUST NOT accept arbitrary key-injection commands over IPC (all input originates strictly from physical hardware).
- **Authenticated Local IPC**: Linux Unix Socket (`0600` + `SO_PEERCRED` UID check); Windows Named Pipe (strict DACL: current user SID + SYSTEM only).
- **Lock/UAC Safe Mode**: Detect Linux `systemd-logind` (`LockedHint`) / Windows Session Lock & Secure Desktop; auto-disable all macros, scripts, chords, and shortcuts, leaving only basic cursor + click + OSK.
- **Zero-Trust User Config**: Imported profiles containing `ShellExec`, `Webhook`, or `.rhai` are disabled by default until user approves; enforce SHA-256 hash pinning. Rhai runs in zero-I/O sandbox with strict `max_operations` limit.
- **Fail-Safe**: Watchdog releases all virtual keys if controller disconnects or `cedryu-agent` drops >200ms. Hardcoded non-overridable Panic Combo (`L1+R1+Select+Start` held 3s) resets layers/macros to safe mouse mode.
- **Anti-AV Hygiene**: NEVER use `SetWindowsHookEx`, NEVER pack with UPX, NEVER stealth-write Run registry keys. Embed full Windows PE metadata (`0.1.0`) & Manifest via `winresource` in `build.rs`.

## 3. Feature Phases (All targeting initial release v0.1.0)
- **Phase 1 (MVP Core + IPC)**: Init 4-crate Workspace (`0.1.0`); `cedryu-common` IPC & basic Config; `cedryu-core` with Switch Pro/Generic gamepad + Mouse + Virtual Xbox (graceful fallback if ViGEm missing) + Watchdog + Panic Combo + Auth IPC; `cedryu-ctl` status/toggle commands.
- **Phase 2 (Multi-Controller)**: `InputDriver` trait, VID/PID hotplug Device Manager (Switch Pro, DualSense, DS4, Xbox, Generic fallback), self-loop blacklist (ignore own virtual devices), multi-player slots (Slot 1 controls desktop mouse).
- **Phase 3 (Flexible Engine & GUI)**: Mixin config inheritance (`extends`/`includes`), Additive Action Layers, Multi-press (Tap/Double/Long/Release), Chords, Dual-stage triggers, Multi-node Spline curves, Radial/Axial/Square deadzone + Anti-deadzone + Outer Ring + Mouse Region, Gyro/Touchpad, Conditional Rules, Foreground window auto-profile, Sandboxed Rhai + SHA-256 pinning, `cedryu-agent` GUI (Basic/Expert) + System Tray.
- **Phase 4 (Boot-Time Mouse-less & Packaging)**: Lock/UAC Safe Mode, hardcoded `Home` Rescue Layer (`Alt+Tab`, Task Manager, Volume, Power/Audio overlay) & OSK trigger, hardened Linux system-level `systemd` unit + BlueZ auto-reconnect script, Windows Service registration, `build.rs` metadata (`0.1.0`), `cargo-wix` MSI config, GitHub Actions CI + `winget-releaser`.