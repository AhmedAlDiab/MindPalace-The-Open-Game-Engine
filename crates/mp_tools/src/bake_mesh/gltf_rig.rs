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
    vertex_joints: Vec<[u16; 4]>,
    vertex_weights: Vec<[f32; 4]>,
) -> (Option<BakeSkin>, BTreeMap<usize, u16>) {
    let mut node_to_joint = BTreeMap::new();
    let Some(skin) = doc.skins().next() else {
        return (None, node_to_joint);
    };
    let reader = skin.reader(|b| Some(&buffers[b.index()]));
    let ibms: Vec<[[f32; 4]; 4]> = reader
        .read_inverse_bind_matrices()
        .map(|it| it.collect())
        .unwrap_or_default();
    let joint_nodes: Vec<_> = skin.joints().take(MAX_SKIN_JOINTS).collect();
    for (ji, node) in joint_nodes.iter().enumerate() {
        node_to_joint.insert(node.index(), ji as u16);
    }
    let mut parent_map = BTreeMap::new();
    for node in doc.nodes() {
        for child in node.children() {
            parent_map.insert(child.index(), node.index());
        }
    }
    let identity = [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ];
    let mut joints = Vec::with_capacity(joint_nodes.len());
    for (ji, node) in joint_nodes.iter().enumerate() {
        let (t, r, s) = node.transform().decomposed();
        let parent = parent_map
            .get(&node.index())
            .and_then(|pn| node_to_joint.get(pn).copied())
            .map_or(-1i16, |p| p as i16);
        joints.push(BakeJoint {
            parent,
            inverse_bind: ibms.get(ji).copied().unwrap_or(identity),
            rest_translation: t,
            rest_rotation: r,
            rest_scale: s,
        });
    }
    (
        Some(BakeSkin {
            joints,
            vertex_joints,
            vertex_weights,
        }),
        node_to_joint,
    )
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
