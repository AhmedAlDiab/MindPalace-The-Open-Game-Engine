//! Deterministic, zero-allocation skeletal skinning and dynamic `SkinUniform` ring.
//!
//! `SkinUniform` is `64 × mat4x4<f32> = 4,096 B` (well inside the GLES3/WebGL2
//! `16 KB` uniform-buffer limit) and uses a per-frame dynamic offset cursor so
//! multiple skinned meshes drawn in one `CommandList` never clobber each other.

use bytemuck::{Pod, Zeroable};
use mp_core::{Mat4, Quat, Vec3};
use mp_render::{
    BindGroupEntryDesc, BindGroupId, BindGroupLayoutId, BufferDesc, BufferId, BufferUsage,
    GpuBackend,
};

/// Maximum skin joints constant.
pub const MAX_SKIN_JOINTS: usize = 64;

/// Per-vertex skinning attributes (slot 1: `@location(4) joints`, `@location(5) weights`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct SkinVertex3D {
    /// Joints.
    pub joints: [u32; 4],
    /// Weights.
    pub weights: [f32; 4],
}

/// GPU joint-matrix palette uniform (`@group(3) @binding(0)`, `4,096 B`).
#[repr(C, align(16))]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct SkinUniform {
    /// Joints.
    pub joints: [[[f32; 4]; 4]; MAX_SKIN_JOINTS],
}

const _: () = assert!(core::mem::size_of::<SkinUniform>() == 4096);

impl Default for SkinUniform {
    fn default() -> Self {
        Self {
            joints: [Mat4::IDENTITY.to_cols_array_2d(); MAX_SKIN_JOINTS],
        }
    }
}

/// One joint in a [`Skeleton3D`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Joint3D {
    /// Parent joint index, or `-1` for roots.
    pub parent: i16,
    /// Inverse bind.
    pub inverse_bind: [[f32; 4]; 4],
    /// Rest translation.
    pub rest_translation: [f32; 3],
    /// Rest rotation.
    pub rest_rotation: [f32; 4],
    /// Rest scale.
    pub rest_scale: [f32; 3],
}

/// Static skeleton definition loaded from an `MPM2` asset.
#[derive(Clone, Debug, PartialEq)]
pub struct Skeleton3D {
    /// Joints.
    pub joints: Vec<Joint3D>,
}

/// Reusable zero-allocation local/world/skin evaluation workspace.
#[derive(Clone, Debug)]
pub struct SkeletonPose3D {
    /// Translations.
    pub translations: Vec<[f32; 3]>,
    /// Rotations.
    pub rotations: Vec<[f32; 4]>,
    /// Scales.
    pub scales: Vec<[f32; 3]>,
    world: Vec<Mat4>,
    /// Uniform.
    pub uniform: SkinUniform,
}

impl SkeletonPose3D {
    /// Allocate reusable pose storage matching `skeleton`'s rest pose.
    pub fn from_skeleton(skeleton: &Skeleton3D) -> Self {
        let count = skeleton.joints.len().min(MAX_SKIN_JOINTS);
        let mut translations = Vec::with_capacity(count);
        let mut rotations = Vec::with_capacity(count);
        let mut scales = Vec::with_capacity(count);
        for j in &skeleton.joints[..count] {
            translations.push(j.rest_translation);
            rotations.push(j.rest_rotation);
            scales.push(j.rest_scale);
        }
        Self {
            translations,
            rotations,
            scales,
            world: vec![Mat4::IDENTITY; count],
            uniform: SkinUniform::default(),
        }
    }

    /// Reset pose back to rest transforms with zero heap allocations.
    pub fn reset_to_rest(&mut self, skeleton: &Skeleton3D) {
        let count = self.translations.len().min(skeleton.joints.len());
        for i in 0..count {
            self.translations[i] = skeleton.joints[i].rest_translation;
            self.rotations[i] = skeleton.joints[i].rest_rotation;
            self.scales[i] = skeleton.joints[i].rest_scale;
        }
    }
}

/// Evaluate world and final skinning matrices into `pose` with zero heap allocs.
pub fn eval_skin_matrices(skeleton: &Skeleton3D, pose: &mut SkeletonPose3D) {
    let count = skeleton
        .joints
        .len()
        .min(pose.translations.len())
        .min(MAX_SKIN_JOINTS);
    for i in 0..count {
        let t = Vec3::from_array(pose.translations[i]);
        let r = Quat::from_array(pose.rotations[i]).normalize();
        let s = Vec3::from_array(pose.scales[i]);
        let local = Mat4::from_scale_rotation_translation(s, r, t);
        let parent = skeleton.joints[i].parent;
        let world = if parent >= 0 && (parent as usize) < i {
            pose.world[parent as usize] * local
        } else {
            local
        };
        pose.world[i] = world;
        let ibm = Mat4::from_cols_array_2d(&skeleton.joints[i].inverse_bind);
        pose.uniform.joints[i] = (world * ibm).to_cols_array_2d();
    }
}

/// Per-frame dynamic uniform ring for `@group(3) @binding(0)` [`SkinUniform`].
/// Reset `cursor = 0` in `begin_frame()` so multiple skinned draws in a single
/// `CommandList` never overwrite earlier joint palettes.
pub struct SkinUniformRing {
    /// Buffer.
    pub buffer: BufferId,
    /// Bind group.
    pub bind_group: BindGroupId,
    /// Stride.
    pub stride: u64,
    /// Capacity.
    pub capacity: u32,
    cursor: u32,
}

impl SkinUniformRing {
    /// Allocate a ring of `initial_slots` aligned `SkinUniform` entries.
    pub fn new(
        backend: &mut dyn GpuBackend,
        layout: BindGroupLayoutId,
        initial_slots: u32,
    ) -> Result<Self, String> {
        let align = u64::from(backend.limits().min_uniform_buffer_offset_alignment.max(1));
        let size = core::mem::size_of::<SkinUniform>() as u64;
        let stride = size.div_ceil(align) * align;
        let capacity = initial_slots.max(1);
        let buffer = backend
            .create_buffer(&BufferDesc {
                label: "mp_3d_skin_uniform_ring",
                size: stride * capacity as u64,
                usage: BufferUsage::UNIFORM | BufferUsage::COPY_DST,
            })
            .map_err(|e| e.to_string())?;
        let bind_group = backend
            .create_bind_group(
                "mp_3d_skin_bg",
                layout,
                &[BindGroupEntryDesc::Buffer {
                    binding: 0,
                    buffer,
                    offset: 0,
                    size,
                }],
            )
            .map_err(|e| e.to_string())?;
        Ok(Self {
            buffer,
            bind_group,
            stride,
            capacity,
            cursor: 0,
        })
    }

    /// Reset dynamic offset cursor at frame start.
    pub fn begin_frame(&mut self) {
        self.cursor = 0;
    }

    /// Upload `uniform` to the next ring slot and return its byte offset.
    pub fn push(&mut self, backend: &dyn GpuBackend, uniform: &SkinUniform) -> Result<u32, String> {
        if self.cursor >= self.capacity {
            return Err("skin uniform ring capacity exceeded".to_owned());
        }
        let offset = (self.cursor as u64) * self.stride;
        self.cursor += 1;
        backend
            .write_buffer_immediate(self.buffer, offset, bytemuck::bytes_of(uniform))
            .map_err(|e| e.to_string())?;
        Ok(offset as u32)
    }

    /// Destroy GPU resources owned by this ring.
    pub fn destroy(self, backend: &mut dyn GpuBackend) {
        backend.destroy_bind_group(self.bind_group);
        backend.destroy_buffer(self.buffer);
    }
}
