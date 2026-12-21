//! Host-only Spine JSON (v3.8 & v4.x) skeleton baker.
//!
//! Flattens bone hierarchies and slot attachment timelines at a fixed FPS into
//! compact deterministic `.spine.baked.json` tracks with zero runtime skinning
//! cost and zero Android binary footprint.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub mod eval;
pub mod parse;
mod parse_anim;

/// Minimum supported sampling rate (frames per second).
pub const MIN_SPINE_FPS: u32 = 1;
/// Maximum supported sampling rate (frames per second).
pub const MAX_SPINE_FPS: u32 = 120;
/// Hard per-animation frame ceiling to guard against huge durations.
pub const MAX_SPINE_FRAMES: u32 = 36_000;

/// Options controlling [`bake_spine`].
#[derive(Clone, Copy, Debug)]
pub struct SpineBakeOptions {
    pub fps: u32,
    pub scale: f32,
}

impl Default for SpineBakeOptions {
    fn default() -> Self {
        Self {
            fps: 60,
            scale: 1.0,
        }
    }
}

/// Summary report emitted by [`bake_spine`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SpineBakeReport {
    pub skeleton: String,
    pub fps: u32,
    pub animations: Vec<String>,
    pub bone_count: usize,
    pub slot_count: usize,
    pub warnings: Vec<String>,
    pub out_path: PathBuf,
    pub bytes: usize,
    pub digest: String,
}

/// Baked deterministic output document written to `.spine.baked.json`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BakedSpine {
    pub version: u32,
    pub skeleton: String,
    pub fps: u32,
    pub scale: f32,
    pub slot_order: Vec<String>,
    pub animations: std::collections::BTreeMap<String, BakedAnimation>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

/// One baked animation sampled at fixed FPS.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BakedAnimation {
    pub duration: f32,
    pub frame_count: usize,
    /// Per-slot tracks preserving draw order.
    pub slots: Vec<BakedSlotTrack>,
}

/// Flattened world-space keyframes for one slot.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BakedSlotTrack {
    pub name: String,
    pub frames: Vec<BakedSlotFrame>,
}

/// One world-space transform + attachment sample for a slot.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BakedSlotFrame {
    pub x: f32,
    pub y: f32,
    pub rot_rad: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub attachment: Option<String>,
    pub visible: bool,
}

/// Read, validate, flatten, and write a Spine JSON skeleton to `out_path`.
pub fn bake_spine(
    input: impl AsRef<Path>,
    out_path: impl AsRef<Path>,
    options: &SpineBakeOptions,
) -> Result<SpineBakeReport, String> {
    let input = input.as_ref();
    let out_path = out_path.as_ref();
    if !(MIN_SPINE_FPS..=MAX_SPINE_FPS).contains(&options.fps) {
        return Err(format!(
            "fps {} is outside {MIN_SPINE_FPS}..={MAX_SPINE_FPS}",
            options.fps
        ));
    }
    if !options.scale.is_finite() || options.scale <= 0.0 {
        return Err(format!("scale {} must be finite and > 0", options.scale));
    }

    let raw = std::fs::read_to_string(input)
        .map_err(|err| format!("could not read {}: {err}", input.display()))?;
    let parsed = parse::parse_spine_json(&raw)?;
    let baked = eval::flatten_spine(&parsed, options)?;

    let bytes = serde_json::to_vec_pretty(&baked)
        .map_err(|err| format!("could not serialize baked spine: {err}"))?;
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|err| format!("could not create {}: {err}", parent.display()))?;
    }
    std::fs::write(out_path, &bytes)
        .map_err(|err| format!("could not write {}: {err}", out_path.display()))?;

    let digest = format!("{:016x}", fnv1a64(&bytes));
    let animations: Vec<String> = baked.animations.keys().cloned().collect();
    Ok(SpineBakeReport {
        skeleton: baked.skeleton,
        fps: baked.fps,
        animations,
        bone_count: parsed.bones.len(),
        slot_count: parsed.slots.len(),
        warnings: baked.warnings,
        out_path: out_path.to_path_buf(),
        bytes: bytes.len(),
        digest,
    })
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}
