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
use cedryu_common::profile::sha256_hex;
use cedryu_common::CanonicalInputState;
use rhai::{Dynamic, Engine, Scope};
use std::fs;
use std::path::Path;
use thiserror::Error;

const MAX_RHAI_OPERATIONS: u64 = 10_000;

#[derive(Debug, Error)]
pub enum SandboxError {
    #[error("SHA-256 mismatch: expected {expected}, actual {actual}")]
    HashMismatch { expected: String, actual: String },
    #[error("failed to read script {path}: {source}")]
    Io {
        path: String,
        #[source]
        source: std::io::Error,
    },
    #[error("Rhai execution error: {0}")]
    Rhai(String),
}

/// Zero-I/O sandboxed Rhai script evaluator with strict `max_operations` limit and SHA-256 pinning.
pub struct SandboxedRhaiRunner {
    engine: Engine,
}

impl SandboxedRhaiRunner {
    pub fn new() -> Self {
        let mut engine = Engine::new_raw();
        engine.set_max_operations(MAX_RHAI_OPERATIONS);
        engine.set_max_call_levels(16);
        engine.set_max_expr_depths(32, 32);
        Self { engine }
    }

    pub fn run_inline_or_file(
        &self,
        script_path: Option<&str>,
        inline_script: Option<&str>,
        expected_sha256: Option<&str>,
        input: &CanonicalInputState,
    ) -> Result<Dynamic, SandboxError> {
        let source = if let Some(inline) = inline_script {
            inline.to_string()
        } else if let Some(path) = script_path {
            fs::read_to_string(Path::new(path)).map_err(|source| SandboxError::Io {
                path: path.to_string(),
                source,
            })?
        } else {
            return Ok(Dynamic::UNIT);
        };

        if let Some(expected) = expected_sha256 {
            let actual = sha256_hex(source.as_bytes());
            if !actual.eq_ignore_ascii_case(expected) {
                return Err(SandboxError::HashMismatch {
                    expected: expected.to_string(),
                    actual,
                });
            }
        }

        let mut scope = Scope::new();
        scope.push_constant("left_x", input.left_stick.x as f64);
        scope.push_constant("left_y", input.left_stick.y as f64);
        scope.push_constant("right_x", input.right_stick.x as f64);
        scope.push_constant("right_y", input.right_stick.y as f64);
        scope.push_constant("left_trigger", input.left_trigger as f64);
        scope.push_constant("right_trigger", input.right_trigger as f64);
        scope.push_constant("buttons", input.buttons.0 as i64);

        self.engine
            .eval_with_scope::<Dynamic>(&mut scope, &source)
            .map_err(|e| SandboxError::Rhai(e.to_string()))
    }
}
