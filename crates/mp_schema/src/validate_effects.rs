//! Semantic validation for scene effects (`flipbooks`, `tweens`,
//! `particle_emitters`, `transitions`).

use std::collections::BTreeSet;

use super::{ValidationReport, check_color};
use crate::Scene;

pub(super) fn validate_effects(file: &str, scene: &Scene, report: &mut ValidationReport) {
    if scene.flipbooks.len() > crate::MAX_FLIPBOOKS {
        report.error(
            file,
            "$.flipbooks",
            "TOO_MANY_FLIPBOOKS",
            format!(
                "scene declares {} flipbooks; maximum is {}",
                scene.flipbooks.len(),
                crate::MAX_FLIPBOOKS
            ),
        );
    }
    let assigned_ids: BTreeSet<u64> = crate::hierarchy::assigned_scene_ids(scene)
        .0
        .into_iter()
        .collect();

    for (i, clip) in scene.flipbooks.iter().enumerate() {
        let base = format!("$.flipbooks[{i}]");
        if !assigned_ids.contains(&clip.entity) {
            report.error(
                file,
                format!("{base}.entity"),
                "MISSING_ENTITY",
                format!("entity id {} does not exist in scene entities", clip.entity),
            );
        }
        if clip.atlas.trim().is_empty() {
            report.error(
                file,
                format!("{base}.atlas"),
                "EMPTY_ASSET_PATH",
                "flipbook atlas path must not be empty",
            );
        }
        if clip.frames.is_empty() {
            report.error(
                file,
                format!("{base}.frames"),
                "EMPTY_FRAMES",
                "flipbook must list at least one frame",
            );
        } else {
            for (j, frame) in clip.frames.iter().enumerate() {
                if frame.trim().is_empty() {
                    report.error(
                        file,
                        format!("{base}.frames[{j}]"),
                        "EMPTY_FRAME",
                        "flipbook frame name must not be empty",
                    );
                }
            }
        }
        if !clip.fps.is_finite() || clip.fps <= 0. || clip.fps > 3840. {
            report.error(
                file,
                format!("{base}.fps"),
                "INVALID_FPS",
                "fps must be finite and in (0, 3840]",
            );
        }
        if !clip.z_layer.is_finite() {
            report.error(
                file,
                format!("{base}.z_layer"),
                "NON_FINITE",
                "z_layer must be finite",
            );
        }
    }

    for (i, t) in scene.tweens.iter().enumerate() {
        let base = format!("$.tweens[{i}]");
        if !assigned_ids.contains(&t.entity) {
            report.error(
                file,
                format!("{base}.entity"),
                "MISSING_ENTITY",
                format!("entity id {} does not exist in scene entities", t.entity),
            );
        }
        for (field, valid) in [
            ("seconds", t.seconds.is_finite() && t.seconds >= 0.),
            ("from", t.from.iter().all(|x| x.is_finite())),
            ("to", t.to.iter().all(|x| x.is_finite())),
        ] {
            if !valid {
                report.error(
                    file,
                    format!("{base}.{field}"),
                    "INVALID_TWEEN",
                    "expected finite values and nonnegative duration",
                );
            }
        }
    }

    for (i, emitter) in scene.particle_emitters.iter().enumerate() {
        let base = format!("$.particle_emitters[{i}]");
        if !assigned_ids.contains(&emitter.entity) {
            report.error(
                file,
                format!("{base}.entity"),
                "MISSING_ENTITY",
                format!(
                    "entity id {} does not exist in scene entities",
                    emitter.entity
                ),
            );
        }
        if !emitter.lifetime.is_finite() || emitter.lifetime <= 0. {
            report.error(
                file,
                format!("{base}.lifetime"),
                "INVALID_EMITTER",
                "lifetime must be finite and positive",
            );
        }
        if !emitter.speed[0].is_finite()
            || !emitter.speed[1].is_finite()
            || emitter.speed[0] < 0.
            || emitter.speed[1] < 0.
            || emitter.speed[0] > emitter.speed[1]
        {
            report.error(
                file,
                format!("{base}.speed"),
                "INVALID_EMITTER",
                "speed must be finite, non-negative, and ordered [min, max]",
            );
        }
        if !emitter.gravity[0].is_finite() || !emitter.gravity[1].is_finite() {
            report.error(
                file,
                format!("{base}.gravity"),
                "NON_FINITE",
                "gravity components must be finite",
            );
        }
        if !emitter.start_size.is_finite() || emitter.start_size < 0. {
            report.error(
                file,
                format!("{base}.start_size"),
                "INVALID_EMITTER",
                "start_size must be finite and non-negative",
            );
        }
        if !emitter.end_size.is_finite() || emitter.end_size < 0. {
            report.error(
                file,
                format!("{base}.end_size"),
                "INVALID_EMITTER",
                "end_size must be finite and non-negative",
            );
        }
        if !emitter.rate.is_finite() || emitter.rate < 0. {
            report.error(
                file,
                format!("{base}.rate"),
                "INVALID_EMITTER",
                "rate must be finite and non-negative",
            );
        }
        check_color(
            file,
            &format!("{base}.start_color"),
            &emitter.start_color,
            report,
        );
        check_color(
            file,
            &format!("{base}.end_color"),
            &emitter.end_color,
            report,
        );
    }

    for (i, tr) in scene.transitions.iter().enumerate() {
        let base = format!("$.transitions[{i}]");
        let out_ok = tr.out_seconds.is_finite() && tr.out_seconds >= 0.;
        let in_ok = tr.in_seconds.is_finite() && tr.in_seconds >= 0.;
        if !out_ok {
            report.error(
                file,
                format!("{base}.out_seconds"),
                "INVALID_TRANSITION",
                "out_seconds must be finite and non-negative",
            );
        }
        if !in_ok {
            report.error(
                file,
                format!("{base}.in_seconds"),
                "INVALID_TRANSITION",
                "in_seconds must be finite and non-negative",
            );
        }
        if out_ok && in_ok && tr.out_seconds + tr.in_seconds <= 0. {
            report.error(
                file,
                base,
                "INVALID_TRANSITION",
                "transition must have positive out_seconds or in_seconds",
            );
        }
    }
}
