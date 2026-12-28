//! Deterministic fixed-FPS Spine bone-hierarchy flattening and Bezier sampling.

use std::collections::BTreeMap;

use crate::bake_spine::parse::{
    AttachKey, Curve, ParsedAnimation, ParsedSpine, ScalarKey, Vec2Key,
};
use crate::bake_spine::{
    BakedAnimation, BakedSlotFrame, BakedSlotTrack, BakedSpine, MAX_SPINE_FRAMES, SpineBakeOptions,
};

#[derive(Clone, Copy)]
struct WorldPose {
    x: f32,
    y: f32,
    rot_rad: f32,
    scale_x: f32,
    scale_y: f32,
}

/// Flatten spine.
pub fn flatten_spine(
    parsed: &ParsedSpine,
    options: &SpineBakeOptions,
) -> Result<BakedSpine, String> {
    let mut animations = BTreeMap::new();
    for (name, anim) in &parsed.animations {
        let duration = animation_duration(anim);
        if !duration.is_finite() || duration < 0.0 {
            return Err(format!(
                "animation '{name}' has invalid duration {duration}"
            ));
        }
        let raw_frames = (duration * options.fps as f32).ceil() as u64 + 1;
        if raw_frames > u64::from(MAX_SPINE_FRAMES) {
            return Err(format!(
                "animation '{name}' needs {raw_frames} frames (limit {MAX_SPINE_FRAMES})"
            ));
        }
        let frame_count = raw_frames as usize;
        let mut tracks: Vec<BakedSlotTrack> = parsed
            .slots
            .iter()
            .map(|slot| BakedSlotTrack {
                name: slot.name.clone(),
                frames: Vec::with_capacity(frame_count),
            })
            .collect();

        let mut world = vec![
            WorldPose {
                x: 0.0,
                y: 0.0,
                rot_rad: 0.0,
                scale_x: 1.0,
                scale_y: 1.0,
            };
            parsed.bones.len()
        ];

        for frame in 0..frame_count {
            let t = (frame as f32 / options.fps as f32).min(duration);
            for &bidx in &parsed.bone_order {
                let bone = &parsed.bones[bidx];
                let d_rot = anim
                    .rotate
                    .get(&bidx)
                    .map_or(0.0, |k| sample_scalar(k, t, 0.0));
                let (dx, dy) = anim
                    .translate
                    .get(&bidx)
                    .map_or((0.0, 0.0), |k| sample_vec2(k, t, 0.0));
                let (sx, sy) = anim
                    .scale
                    .get(&bidx)
                    .map_or((1.0, 1.0), |k| sample_vec2(k, t, 1.0));

                let lx = (bone.x + dx) * options.scale;
                let ly = (bone.y + dy) * options.scale;
                let lrot = (bone.rot_deg + d_rot).to_radians();
                let lsx = bone.scale_x * sx;
                let lsy = bone.scale_y * sy;

                world[bidx] = if let Some(pidx) = bone.parent {
                    let p = world[pidx];
                    let (sin, cos) = p.rot_rad.sin_cos();
                    let px = lx * p.scale_x;
                    let py = ly * p.scale_y;
                    WorldPose {
                        x: p.x + px * cos - py * sin,
                        y: p.y + px * sin + py * cos,
                        rot_rad: p.rot_rad + lrot,
                        scale_x: p.scale_x * lsx,
                        scale_y: p.scale_y * lsy,
                    }
                } else {
                    WorldPose {
                        x: lx,
                        y: ly,
                        rot_rad: lrot,
                        scale_x: lsx,
                        scale_y: lsy,
                    }
                };
            }

            for (sidx, slot) in parsed.slots.iter().enumerate() {
                let pose = world[slot.bone];
                let attachment = anim.attachment.get(&sidx).map_or_else(
                    || slot.attachment.clone(),
                    |keys| sample_attach(keys, t, &slot.attachment),
                );
                let visible = attachment.is_some();
                tracks[sidx].frames.push(BakedSlotFrame {
                    x: pose.x,
                    y: pose.y,
                    rot_rad: pose.rot_rad,
                    scale_x: pose.scale_x,
                    scale_y: pose.scale_y,
                    attachment,
                    visible,
                });
            }
        }

        animations.insert(
            name.clone(),
            BakedAnimation {
                duration,
                frame_count,
                slots: tracks,
            },
        );
    }

    Ok(BakedSpine {
        version: 1,
        skeleton: parsed.skeleton_name.clone(),
        fps: options.fps,
        scale: options.scale,
        slot_order: parsed.slots.iter().map(|s| s.name.clone()).collect(),
        bone_count: parsed.bones.len(),
        animations,
        warnings: parsed.warnings.clone(),
    })
}

fn animation_duration(anim: &ParsedAnimation) -> f32 {
    let mut max_t = 0.0_f32;
    for keys in anim.rotate.values() {
        for k in keys {
            max_t = max_t.max(k.time);
        }
    }
    for keys in anim.translate.values().chain(anim.scale.values()) {
        for k in keys {
            max_t = max_t.max(k.time);
        }
    }
    for keys in anim.attachment.values() {
        for k in keys {
            max_t = max_t.max(k.time);
        }
    }
    max_t
}

fn sample_scalar(keys: &[ScalarKey], t: f32, default: f32) -> f32 {
    let Some(first) = keys.first() else {
        return default;
    };
    if t <= first.time || keys.len() == 1 {
        return first.value;
    }
    for pair in keys.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if t <= b.time {
            let span = (b.time - a.time).max(1e-6);
            let u = ((t - a.time) / span).clamp(0.0, 1.0);
            let f = eval_curve(a.curve, u, 0);
            return a.value + (b.value - a.value) * f;
        }
    }
    keys.last().map_or(default, |k| k.value)
}

fn sample_vec2(keys: &[Vec2Key], t: f32, default: f32) -> (f32, f32) {
    let Some(first) = keys.first() else {
        return (default, default);
    };
    if t <= first.time || keys.len() == 1 {
        return (first.x, first.y);
    }
    for pair in keys.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        if t <= b.time {
            let span = (b.time - a.time).max(1e-6);
            let u = ((t - a.time) / span).clamp(0.0, 1.0);
            let fx = eval_curve(a.curve, u, 0);
            let fy = eval_curve(a.curve, u, 1);
            return (a.x + (b.x - a.x) * fx, a.y + (b.y - a.y) * fy);
        }
    }
    keys.last().map_or((default, default), |k| (k.x, k.y))
}

fn sample_attach(keys: &[AttachKey], t: f32, default: &Option<String>) -> Option<String> {
    let mut current = default.clone();
    for k in keys {
        if k.time <= t + 1e-6 {
            current = k.name.clone();
        } else {
            break;
        }
    }
    current
}

fn eval_curve(curve: Curve, u: f32, channel: usize) -> f32 {
    match curve {
        Curve::Linear => u,
        Curve::Stepped => 0.0,
        Curve::Bezier(c) => eval_cubic_bezier(u, c[0], c[1], c[2], c[3]),
        Curve::Bezier2(cx, cy) => {
            let c = if channel == 0 { cx } else { cy };
            eval_cubic_bezier(u, c[0], c[1], c[2], c[3])
        }
    }
}

/// Bounded deterministic bisection solver for normalized cubic Bezier easing.
fn eval_cubic_bezier(u: f32, cx1: f32, cy1: f32, cx2: f32, cy2: f32) -> f32 {
    let x1 = cx1.clamp(0.0, 1.0);
    let x2 = cx2.clamp(0.0, 1.0);
    let mut lo = 0.0_f32;
    let mut hi = 1.0_f32;
    let mut s = u.clamp(0.0, 1.0);
    for _ in 0..16 {
        let inv = 1.0 - s;
        let x = 3.0 * inv * inv * s * x1 + 3.0 * inv * s * s * x2 + s * s * s;
        if x < u {
            lo = s;
        } else {
            hi = s;
        }
        s = 0.5 * (lo + hi);
    }
    let inv = 1.0 - s;
    3.0 * inv * inv * s * cy1 + 3.0 * inv * s * s * cy2 + s * s * s
}
