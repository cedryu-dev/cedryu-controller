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
use crate::external::ExternalActionRunner;
use crate::trust::TrustStore;
use crate::window_watch::ForegroundWindow;
use cedryu_common::profile::{
    ActionLayer, ConditionRule, DeadzoneConfig, DeadzoneShape, PressMode, ProfileAction,
    ProfileDocument, SplineCurve, TriggerSide,
};
use cedryu_common::{Button, ButtonSet, CanonicalInputState};
use std::collections::{BTreeSet, HashMap};
use std::time::{Duration, Instant};

const DOUBLE_TAP_WINDOW: Duration = Duration::from_millis(280);
const LONG_PRESS_THRESHOLD: Duration = Duration::from_millis(450);

/// Shapes a stick pair through Radial/Axial/Square deadzones, anti-deadzone, outer ring, and spline curve.
pub fn shape_stick(
    x: f32,
    y: f32,
    dz: &DeadzoneConfig,
    curve: &SplineCurve,
) -> (f32, f32, bool) {
    let inner = dz.inner.clamp(0.0, 0.9);
    let outer = dz.outer.clamp(inner + 0.05, 1.0);
    let anti = dz.anti_deadzone.clamp(0.0, 0.5);

    let (sx, sy, mag) = match dz.shape {
        DeadzoneShape::Radial => {
            let r = (x * x + y * y).sqrt();
            if r <= inner || r <= 1e-5 {
                (0.0, 0.0, 0.0)
            } else {
                let norm = ((r - inner) / (outer - inner)).clamp(0.0, 1.0);
                let curved = curve.evaluate(norm);
                let out_mag = (anti + (1.0 - anti) * curved).clamp(0.0, 1.0);
                let scale = out_mag / r;
                (x * scale, y * scale, r)
            }
        }
        DeadzoneShape::Axial => {
            let ax = |v: f32| -> f32 {
                let a = v.abs();
                if a <= inner {
                    0.0
                } else {
                    let norm = ((a - inner) / (outer - inner)).clamp(0.0, 1.0);
                    let curved = curve.evaluate(norm);
                    v.signum() * (anti + (1.0 - anti) * curved).clamp(0.0, 1.0)
                }
            };
            (ax(x), ax(y), x.abs().max(y.abs()))
        }
        DeadzoneShape::Square => {
            let cheb = x.abs().max(y.abs());
            if cheb <= inner || cheb <= 1e-5 {
                (0.0, 0.0, 0.0)
            } else {
                let norm = ((cheb - inner) / (outer - inner)).clamp(0.0, 1.0);
                let curved = curve.evaluate(norm);
                let out_mag = (anti + (1.0 - anti) * curved).clamp(0.0, 1.0);
                let scale = out_mag / cheb;
                (x * scale, y * scale, cheb)
            }
        }
    };

    let outer_ring = mag >= dz.outer_ring_threshold;
    (sx.clamp(-1.0, 1.0), sy.clamp(-1.0, 1.0), outer_ring)
}

#[derive(Default)]
struct ButtonPressState {
    down_at: Option<Instant>,
    last_tap_at: Option<Instant>,
    long_fired: bool,
}

#[derive(Default)]
struct MultiPressTracker {
    states: HashMap<u32, ButtonPressState>,
}

impl MultiPressTracker {
    fn update(&mut self, buttons: ButtonSet, now: Instant) -> Vec<(u32, PressMode)> {
        let mut events = Vec::new();
        for bit in 0..18u32 {
            let mask = 1u32 << bit;
            let pressed = (buttons.0 & mask) != 0;
            let st = self.states.entry(mask).or_default();

            if pressed {
                if st.down_at.is_none() {
                    st.down_at = Some(now);
                    st.long_fired = false;
                    if let Some(prev_tap) = st.last_tap_at {
                        if now.saturating_duration_since(prev_tap) <= DOUBLE_TAP_WINDOW {
                            events.push((mask, PressMode::DoubleTap));
                            st.last_tap_at = None;
                        }
                    }
                } else if !st.long_fired {
                    if let Some(down) = st.down_at {
                        if now.saturating_duration_since(down) >= LONG_PRESS_THRESHOLD {
                            st.long_fired = true;
                            events.push((mask, PressMode::LongPress));
                        }
                    }
                }
            } else if let Some(down) = st.down_at.take() {
                events.push((mask, PressMode::Release));
                if !st.long_fired && now.saturating_duration_since(down) < LONG_PRESS_THRESHOLD {
                    events.push((mask, PressMode::Tap));
                    st.last_tap_at = Some(now);
                }
                st.long_fired = false;
            }
        }
        events
    }
}

pub enum EngineDirective {
    ToggleMouseMode,
    Notification(String),
}

pub struct ActionEngine {
    pub active_layers: BTreeSet<String>,
    press_tracker: MultiPressTracker,
    prev_buttons: ButtonSet,
    prev_soft_left: bool,
    prev_full_left: bool,
    prev_soft_right: bool,
    prev_full_right: bool,
    prev_outer_ring: bool,
    external: ExternalActionRunner,
}

impl ActionEngine {
    pub fn new() -> Self {
        Self {
            active_layers: BTreeSet::new(),
            press_tracker: MultiPressTracker::default(),
            prev_buttons: ButtonSet::EMPTY,
            prev_soft_left: false,
            prev_full_left: false,
            prev_soft_right: false,
            prev_full_right: false,
            prev_outer_ring: false,
            external: ExternalActionRunner::new(),
        }
    }

    pub fn evaluate(
        &mut self,
        profile: &ProfileDocument,
        input: &CanonicalInputState,
        window: &ForegroundWindow,
        trust: &TrustStore,
        now: Instant,
    ) -> Vec<EngineDirective> {
        let mut directives = Vec::new();

        let (_sx, _sy, outer_ring) = shape_stick(
            input.right_stick.x,
            input.right_stick.y,
            &profile.deadzone,
            &profile.stick_curve,
        );
        let press_events = self.press_tracker.update(input.buttons, now);

        for layer in &profile.layers {
            if !self.is_layer_active(layer, window) {
                continue;
            }

            // Multi-press bindings
            for binding in &layer.bindings {
                let mask = binding.button as u32;
                if press_events
                    .iter()
                    .any(|&(m, mode)| m == mask && mode == binding.mode)
                {
                    self.dispatch_action(&binding.action, trust, input, &mut directives);
                }
            }

            // Chord bindings (rising edge when full chord becomes pressed)
            for chord in &layer.chords {
                let all_now = !chord.buttons.is_empty()
                    && chord.buttons.iter().all(|&b| input.buttons.contains(b));
                let all_prev = !chord.buttons.is_empty()
                    && chord.buttons.iter().all(|&b| self.prev_buttons.contains(b));
                if all_now && !all_prev {
                    self.dispatch_action(&chord.action, trust, input, &mut directives);
                }
            }

            // Dual-stage triggers
            for dst in &layer.dual_stage_triggers {
                let (val, prev_soft, prev_full) = match dst.trigger {
                    TriggerSide::Left => (
                        input.left_trigger,
                        self.prev_soft_left,
                        self.prev_full_left,
                    ),
                    TriggerSide::Right => (
                        input.right_trigger,
                        self.prev_soft_right,
                        self.prev_full_right,
                    ),
                };
                if val >= dst.soft_threshold && !prev_soft {
                    self.dispatch_action(&dst.soft_action, trust, input, &mut directives);
                }
                if val >= dst.full_threshold && !prev_full {
                    self.dispatch_action(&dst.full_action, trust, input, &mut directives);
                }
            }

            // Outer ring trigger
            if outer_ring && !self.prev_outer_ring {
                if let Some(action) = &layer.outer_ring_action {
                    self.dispatch_action(action, trust, input, &mut directives);
                }
            }
        }

        self.prev_buttons = input.buttons;
        self.prev_outer_ring = outer_ring;
        self.prev_soft_left = input.left_trigger >= 0.35;
        self.prev_full_left = input.left_trigger >= 0.90;
        self.prev_soft_right = input.right_trigger >= 0.35;
        self.prev_full_right = input.right_trigger >= 0.90;

        let _ = Button::Home; // keeps Button import used cleanly on all targets
        directives
    }

    fn is_layer_active(&self, layer: &ActionLayer, window: &ForegroundWindow) -> bool {
        if !layer.enabled && !self.active_layers.contains(&layer.name) {
            return false;
        }
        layer.conditions.iter().all(|cond| match cond {
            ConditionRule::ForegroundProcessContains { value } => window
                .process_name
                .to_ascii_lowercase()
                .contains(&value.to_ascii_lowercase()),
            ConditionRule::ForegroundTitleContains { value } => window
                .title
                .to_ascii_lowercase()
                .contains(&value.to_ascii_lowercase()),
            ConditionRule::LayerActive { layer: req } => self.active_layers.contains(req),
        })
    }

    fn dispatch_action(
        &mut self,
        action: &ProfileAction,
        trust: &TrustStore,
        input: &CanonicalInputState,
        directives: &mut Vec<EngineDirective>,
    ) {
        match action {
            ProfileAction::Noop => {}
            ProfileAction::ToggleMouseMode => directives.push(EngineDirective::ToggleMouseMode),
            ProfileAction::ActivateLayer { layer } => {
                self.active_layers.insert(layer.clone());
            }
            ProfileAction::DeactivateLayer { layer } => {
                self.active_layers.remove(layer);
            }
            ProfileAction::Notify { message } => {
                directives.push(EngineDirective::Notification(message.clone()));
            }
            ProfileAction::ShellExec { .. }
            | ProfileAction::Webhook { .. }
            | ProfileAction::RhaiScript { .. } => {
                self.external.execute(action, trust, input);
            }
        }
    }
}
