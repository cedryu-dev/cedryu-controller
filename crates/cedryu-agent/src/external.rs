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
use crate::rhai_sandbox::SandboxedRhaiRunner;
use crate::trust::TrustStore;
use cedryu_common::profile::ProfileAction;
use cedryu_common::CanonicalInputState;
use std::process::Command;

/// Executes user-space external actions ONLY after zero-trust SHA-256 verification.
pub struct ExternalActionRunner {
    rhai: SandboxedRhaiRunner,
}

impl ExternalActionRunner {
    pub fn new() -> Self {
        Self {
            rhai: SandboxedRhaiRunner::new(),
        }
    }

    pub fn execute(
        &self,
        action: &ProfileAction,
        trust: &TrustStore,
        input: &CanonicalInputState,
    ) {
        if !trust.is_action_approved(action) {
            tracing::warn!("blocked untrusted external action pending user SHA-256 approval");
            return;
        }

        match action {
            ProfileAction::ShellExec { program, args, .. } => {
                let prog = program.clone();
                let args = args.clone();
                std::thread::spawn(move || {
                    if let Err(err) = Command::new(&prog).args(&args).spawn() {
                        tracing::error!(program = %prog, %err, "ShellExec failed");
                    }
                });
            }
            ProfileAction::Webhook {
                url, method, body, ..
            } => {
                let url = url.clone();
                let method = method.clone();
                let body = body.clone();
                std::thread::spawn(move || {
                    let req = ureq::request(&method, &url);
                    let res = match body {
                        Some(payload) => req.send_string(&payload),
                        None => req.call(),
                    };
                    if let Err(err) = res {
                        tracing::error!(%url, %err, "Webhook request failed");
                    }
                });
            }
            ProfileAction::RhaiScript {
                script_path,
                inline_script,
                sha256,
            } => {
                if let Err(err) = self.rhai.run_inline_or_file(
                    script_path.as_deref(),
                    inline_script.as_deref(),
                    sha256.as_deref(),
                    input,
                ) {
                    tracing::error!(%err, "sandboxed Rhai script failed");
                }
            }
            _ => {}
        }
    }
}
