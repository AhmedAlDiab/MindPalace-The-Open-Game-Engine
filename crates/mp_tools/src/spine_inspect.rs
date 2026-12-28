//! Pure-Rust inspector for baked Spine artifacts (`.spine.baked.json`).

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::bake_spine::{BakedSpine, MAX_SPINE_FPS, MIN_SPINE_FPS};

/// Per-animation summary included in [`SpineInspectReport`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpineAnimSummary {
    /// Animation name.
    pub name: String,
    /// Number of sampled frames in this animation.
    pub frame_count: usize,
    /// Animation duration in seconds.
    pub duration: f32,
}

/// Validation and budget summary returned by [`inspect_spine_file`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpineInspectReport {
    /// Artifact format identifier (`"spine_baked"`).
    pub format: String,
    /// Schema version from the baked Spine document.
    pub version: u32,
    /// Skeleton name.
    pub skeleton: String,
    /// Sampling rate in frames per second.
    pub fps: u32,
    /// Raw artifact byte size.
    pub byte_size: u64,
    /// Number of bones recorded in the baked document.
    pub bone_count: usize,
    /// Number of slots in `slot_order`.
    pub slot_count: usize,
    /// Number of baked animations.
    pub animation_count: usize,
    /// Animations sorted alphabetically by name.
    pub animations: Vec<SpineAnimSummary>,
    /// Whether every sampled slot transform is finite.
    pub finite_transforms: bool,
    /// Lowercase hex SHA-256 over the raw artifact bytes.
    pub sha256: String,
}

/// Inspect a baked `.spine.baked.json` artifact file.
pub fn inspect_spine_file(path: impl AsRef<Path>) -> Result<SpineInspectReport, String> {
    let path = path.as_ref();
    let bytes =
        std::fs::read(path).map_err(|err| format!("could not read {}: {err}", path.display()))?;
    inspect_spine_bytes(&bytes)
}

/// Validate and summarize raw `.spine.baked.json` bytes.
pub fn inspect_spine_bytes(bytes: &[u8]) -> Result<SpineInspectReport, String> {
    let baked: BakedSpine =
        serde_json::from_slice(bytes).map_err(|err| format!("invalid baked spine JSON: {err}"))?;
    if baked.version != 1 {
        return Err(format!(
            "unsupported baked spine version {} (expected 1)",
            baked.version
        ));
    }
    if !(MIN_SPINE_FPS..=MAX_SPINE_FPS).contains(&baked.fps) {
        return Err(format!(
            "baked spine fps {} is outside {MIN_SPINE_FPS}..={MAX_SPINE_FPS}",
            baked.fps
        ));
    }
    if !baked.scale.is_finite() || baked.scale <= 0.0 {
        return Err(format!("invalid baked spine scale {}", baked.scale));
    }

    let mut animations = Vec::with_capacity(baked.animations.len());
    let mut finite_transforms = true;
    for (name, anim) in &baked.animations {
        if !anim.duration.is_finite() || anim.duration < 0.0 {
            return Err(format!(
                "animation '{name}' has invalid duration {}",
                anim.duration
            ));
        }
        for track in &anim.slots {
            if track.frames.len() != anim.frame_count {
                return Err(format!(
                    "animation '{name}' slot '{}' has {} frames, expected {}",
                    track.name,
                    track.frames.len(),
                    anim.frame_count
                ));
            }
            for frame in &track.frames {
                if !frame.x.is_finite()
                    || !frame.y.is_finite()
                    || !frame.rot_rad.is_finite()
                    || !frame.scale_x.is_finite()
                    || !frame.scale_y.is_finite()
                {
                    finite_transforms = false;
                }
            }
        }
        animations.push(SpineAnimSummary {
            name: name.clone(),
            frame_count: anim.frame_count,
            duration: anim.duration,
        });
    }

    let sha256 = crate::sha256::sha256_hex(&[bytes]);
    Ok(SpineInspectReport {
        format: "spine_baked".to_owned(),
        version: baked.version,
        skeleton: baked.skeleton,
        fps: baked.fps,
        byte_size: bytes.len() as u64,
        bone_count: baked.bone_count,
        slot_count: baked.slot_order.len(),
        animation_count: animations.len(),
        animations,
        finite_transforms,
        sha256,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bake_spine::{BakedAnimation, BakedSlotFrame, BakedSlotTrack};
    use std::collections::BTreeMap;

    #[test]
    fn summarizes_valid_baked_spine_and_rejects_corrupt() {
        let mut animations = BTreeMap::new();
        animations.insert(
            "idle".to_owned(),
            BakedAnimation {
                duration: 0.5,
                frame_count: 1,
                slots: vec![BakedSlotTrack {
                    name: "head".to_owned(),
                    frames: vec![BakedSlotFrame {
                        x: 1.0,
                        y: 2.0,
                        rot_rad: 0.0,
                        scale_x: 1.0,
                        scale_y: 1.0,
                        attachment: Some("face".to_owned()),
                        visible: true,
                    }],
                }],
            },
        );
        let baked = BakedSpine {
            version: 1,
            skeleton: "hero".to_owned(),
            fps: 30,
            scale: 1.0,
            slot_order: vec!["head".to_owned()],
            bone_count: 2,
            animations,
            warnings: vec![],
        };
        let bytes = serde_json::to_vec(&baked).unwrap();
        let report = inspect_spine_bytes(&bytes).unwrap();
        assert_eq!(report.bone_count, 2);
        assert_eq!(report.slot_count, 1);
        assert_eq!(report.animation_count, 1);
        assert!(report.finite_transforms);
        assert_eq!(report.sha256.len(), 64);

        assert!(inspect_spine_bytes(b"{not json").is_err());
    }
}
