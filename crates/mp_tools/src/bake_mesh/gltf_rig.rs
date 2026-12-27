//! Skeletal skin and animation clip extraction helpers for glTF 2.0 imports.

use std::collections::BTreeMap;

use gltf::animation::util::ReadOutputs;
use gltf::animation::{Interpolation, Property};

use super::gltf_import::MAX_SKIN_JOINTS;
use super::mpm2_encode::{
    BakeAnimChannel, BakeAnimClip, BakeChannelPath, BakeInterpolation, BakeJoint, BakeSkin,
};

pub(super) fn extract_skin(
    doc: &gltf::Document,
    buffers: &[gltf::buffer::Data],
    mut vertex_joints: Vec<[u16; 4]>,
    vertex_weights: Vec<[f32; 4]>,
) -> Result<(Option<BakeSkin>, BTreeMap<usize, u16>), String> {
    let mut node_to_joint = BTreeMap::new();
    let Some(skin) = doc.skins().next() else {
        return Ok((None, node_to_joint));
    };
    let reader = skin.reader(|b| Some(&buffers[b.index()]));
    let ibms: Vec<[[f32; 4]; 4]> = reader
        .read_inverse_bind_matrices()
        .map(|it| it.collect())
        .unwrap_or_default();
    let all_joint_nodes: Vec<_> = skin.joints().collect();
    let total_joints = all_joint_nodes.len();
    for vj in &vertex_joints {
        for &j in vj {
            if usize::from(j) >= total_joints {
                return Err(format!(
                    "glTF JOINTS_0 index {j} out of range for skin with {total_joints} joints"
                ));
            }
            if total_joints > MAX_SKIN_JOINTS && usize::from(j) >= MAX_SKIN_JOINTS {
                return Err(format!(
                    "glTF skin has {total_joints} joints (max {MAX_SKIN_JOINTS}) and JOINTS_0 references joint {j}; refusing to truncate"
                ));
            }
        }
    }
    let mut orig_all_node_to_joint = BTreeMap::new();
    for (ji, node) in all_joint_nodes.iter().enumerate() {
        orig_all_node_to_joint.insert(node.index(), ji);
    }
    let mut parent_map = BTreeMap::new();
    for node in doc.nodes() {
        for child in node.children() {
            parent_map.insert(child.index(), node.index());
        }
    }
    let kept_count = total_joints.min(MAX_SKIN_JOINTS);
    let mut orig_parent = Vec::with_capacity(kept_count);
    for (ji, node) in all_joint_nodes.iter().take(kept_count).enumerate() {
        let parent_ji = parent_map
            .get(&node.index())
            .and_then(|pn| orig_all_node_to_joint.get(pn).copied());
        if let Some(pji) = parent_ji
            && pji >= MAX_SKIN_JOINTS
        {
            return Err(format!(
                "glTF skin has {total_joints} joints (max {MAX_SKIN_JOINTS}) and kept joint {ji} has parent joint {pji}; refusing to truncate"
            ));
        }
        orig_parent.push(parent_ji);
    }
    // Deterministic topological order (smallest original index tie-break).
    let mut placed = vec![false; kept_count];
    let mut order = Vec::with_capacity(kept_count);
    for _ in 0..kept_count {
        let next =
            (0..kept_count).find(|&i| !placed[i] && orig_parent[i].is_none_or(|p| placed[p]));
        let Some(idx) = next else {
            return Err("glTF skin joint hierarchy contains a cycle".to_owned());
        };
        placed[idx] = true;
        order.push(idx);
    }
    let mut old_to_new = vec![0u16; kept_count];
    for (new_idx, &old_idx) in order.iter().enumerate() {
        old_to_new[old_idx] = new_idx as u16;
        node_to_joint.insert(all_joint_nodes[old_idx].index(), new_idx as u16);
    }
    let identity = [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ];
    let mut joints = Vec::with_capacity(kept_count);
    for &old_idx in &order {
        let node = &all_joint_nodes[old_idx];
        let (t, r, s) = node.transform().decomposed();
        let parent = orig_parent[old_idx].map_or(-1i16, |p| old_to_new[p] as i16);
        joints.push(BakeJoint {
            parent,
            inverse_bind: ibms.get(old_idx).copied().unwrap_or(identity),
            rest_translation: t,
            rest_rotation: r,
            rest_scale: s,
        });
    }
    for vj in &mut vertex_joints {
        for j in vj {
            *j = old_to_new[usize::from(*j)];
        }
    }
    Ok((
        Some(BakeSkin {
            joints,
            vertex_joints,
            vertex_weights,
        }),
        node_to_joint,
    ))
}

pub(super) fn extract_animations(
    doc: &gltf::Document,
    buffers: &[gltf::buffer::Data],
    node_to_joint: &BTreeMap<usize, u16>,
    morph_count: usize,
) -> Vec<BakeAnimClip> {
    let mut clips = Vec::new();
    for (ci, anim) in doc.animations().enumerate() {
        let mut channels = Vec::new();
        let mut duration_secs = 0.0f32;
        for ch in anim.channels() {
            let target = ch.target();
            let node_idx = target.node().index();
            let path = match target.property() {
                Property::Translation => BakeChannelPath::Translation,
                Property::Rotation => BakeChannelPath::Rotation,
                Property::Scale => BakeChannelPath::Scale,
                Property::MorphTargetWeights => BakeChannelPath::MorphWeights,
            };
            let target_index = if path == BakeChannelPath::MorphWeights {
                0
            } else {
                match node_to_joint.get(&node_idx) {
                    Some(&ji) => ji,
                    None => continue,
                }
            };
            let interpolation = match ch.sampler().interpolation() {
                Interpolation::Step => BakeInterpolation::Step,
                Interpolation::Linear => BakeInterpolation::Linear,
                Interpolation::CubicSpline => BakeInterpolation::CubicSpline,
            };
            let reader = ch.reader(|b| Some(&buffers[b.index()]));
            let Some(times_it) = reader.read_inputs() else {
                continue;
            };
            let times: Vec<f32> = times_it.collect();
            if let Some(&last) = times.last() {
                duration_secs = duration_secs.max(last);
            }
            let Some(outputs) = reader.read_outputs() else {
                continue;
            };
            let values: Vec<f32> = match outputs {
                ReadOutputs::Translations(it) => it.flatten().collect(),
                ReadOutputs::Rotations(it) => it.into_f32().flatten().collect(),
                ReadOutputs::Scales(it) => it.flatten().collect(),
                ReadOutputs::MorphTargetWeights(it) => {
                    let _ = morph_count;
                    it.into_f32().collect()
                }
            };
            channels.push(BakeAnimChannel {
                target_index,
                path,
                interpolation,
                times,
                values,
            });
        }
        if !channels.is_empty() {
            clips.push(BakeAnimClip {
                name: anim
                    .name()
                    .map_or_else(|| format!("clip_{ci}"), str::to_owned),
                duration_secs,
                channels,
            });
        }
    }
    clips
}
