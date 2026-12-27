//! Reusable zero-allocation multi-draw and instancing list with 64-bit sort
//! keys and explicit `Opaque -> AlphaMask -> Transparent` pass ordering.

use mp_core::Aabb3;

use crate::camera::Camera3D;
use crate::culling::{Frustum3D, SoftwareOccluder3D, frustum_intersects_aabb};
use crate::lod::{LodChain3D, select_lod};
use crate::material::{InstanceData3D, MaterialId, PassKind3D};
use crate::mesh::MeshSlice3D;
use crate::uniforms::ObjectUniform;

/// Counters returned by [`DrawList3D::cull_and_select_lod`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CullStats3D {
    /// Tested.
    pub tested: usize,
    /// Kept.
    pub kept: usize,
    /// Frustum culled.
    pub frustum_culled: usize,
    /// Occluded.
    pub occluded: usize,
    /// Level of detail switched.
    pub lod_switched: usize,
}

#[derive(Clone, Copy, Debug)]
struct CullMeta3D {
    bounds: Option<Aabb3>,
    lod_chain: Option<LodChain3D>,
}

/// A single indexed draw item queued inside [`DrawList3D`].
#[derive(Clone, Copy, Debug)]
pub struct DrawItem3D {
    /// Mesh.
    pub mesh: MeshSlice3D,
    /// Material.
    pub material: MaterialId,
    /// Object.
    pub object: ObjectUniform,
    /// Whether cast shadows is enabled.
    pub cast_shadows: bool,
    /// Optional explicit view-space depth override for sorting.
    pub depth_override: Option<f32>,
}

/// An instanced batch queued inside [`DrawList3D`].
#[derive(Clone, Copy, Debug)]
pub struct InstancedDraw3D {
    /// Mesh.
    pub mesh: MeshSlice3D,
    /// Material.
    pub material: MaterialId,
    /// Instance start.
    pub instance_start: u32,
    /// Instance count.
    pub instance_count: u32,
    /// Bounds center.
    pub bounds_center: [f32; 3],
    /// Whether cast shadows is enabled.
    pub cast_shadows: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DrawEntryKind {
    Single(u32),
    Instanced(u32),
}

/// 64-bit sort key ordering `Opaque -> AlphaMask -> Transparent` with quantized
/// linear view-space depth.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct DrawSortKey(pub u64);

impl DrawSortKey {
    /// Build a sort key for `pass`.
    /// - `Opaque` / `AlphaMask`: `[pass:2][pipe:2][mat:16][mesh:16][depth:16][tie:12]`
    ///   (groups state changes and draws front-to-back within each group).
    /// - `Transparent`: `[pass:2][!depth:16][mat:16][mesh:16][tie:14]`
    ///   (strict back-to-front ordering).
    pub const fn new(
        pass: PassKind3D,
        instanced: bool,
        double_sided: bool,
        material: MaterialId,
        mesh_id: u64,
        depth_q16: u16,
        order: u32,
    ) -> Self {
        let p = (pass as u64) & 0x3;
        let m = (material.0 as u64) & 0xFFFF;
        let g = (mesh_id ^ (mesh_id >> 16) ^ (mesh_id >> 32) ^ (mesh_id >> 48)) & 0xFFFF;
        let d = depth_q16 as u64;
        match pass {
            PassKind3D::Opaque | PassKind3D::AlphaMask => {
                let pipe = ((instanced as u64) << 1) | (double_sided as u64);
                let tie = (order as u64) & 0x0FFF;
                Self((p << 62) | (pipe << 60) | (m << 44) | (g << 28) | (d << 12) | tie)
            }
            PassKind3D::Transparent => {
                let inv_d = 0xFFFF_u64 - d;
                let tie = (order as u64) & 0x3FFF;
                Self((p << 62) | (inv_d << 46) | (m << 30) | (g << 14) | tie)
            }
        }
    }

    /// Pass.
    pub const fn pass(self) -> PassKind3D {
        match (self.0 >> 62) & 0x3 {
            0 => PassKind3D::Opaque,
            1 => PassKind3D::AlphaMask,
            _ => PassKind3D::Transparent,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct SortedDrawEntry {
    pub key: DrawSortKey,
    pub order: u32,
    pub kind: DrawEntryKind,
}

/// Reusable per-frame list of single and instanced 3D draws.
/// Calling [`DrawList3D::clear`] retains all heap capacities for zero-alloc frames.
#[derive(Clone, Debug, Default)]
pub struct DrawList3D {
    items: Vec<DrawItem3D>,
    cull_meta: Vec<Option<CullMeta3D>>,
    instanced: Vec<InstancedDraw3D>,
    instances: Vec<InstanceData3D>,
    sorted: Vec<SortedDrawEntry>,
}

impl DrawList3D {
    /// Create a new instance.
    pub fn new() -> Self {
        Self::default()
    }

    /// Return a copy configured with capacity.
    pub fn with_capacity(items: usize, instanced_batches: usize, instances: usize) -> Self {
        Self {
            items: Vec::with_capacity(items),
            cull_meta: Vec::with_capacity(items),
            instanced: Vec::with_capacity(instanced_batches),
            instances: Vec::with_capacity(instances),
            sorted: Vec::with_capacity(items + instanced_batches),
        }
    }

    /// Clear all queued draws and instance data while retaining heap capacity.
    pub fn clear(&mut self) {
        self.items.clear();
        self.cull_meta.clear();
        self.instanced.clear();
        self.instances.clear();
        self.sorted.clear();
    }

    /// Return `true` when empty.
    pub fn is_empty(&self) -> bool {
        self.items.is_empty() && self.instanced.is_empty()
    }

    /// Item count.
    pub fn item_count(&self) -> usize {
        self.items.len()
    }

    /// Instanced batch count.
    pub fn instanced_batch_count(&self) -> usize {
        self.instanced.len()
    }

    /// Instance count.
    pub fn instance_count(&self) -> usize {
        self.instances.len()
    }

    /// Push.
    pub fn push(&mut self, item: DrawItem3D) {
        self.items.push(item);
        self.cull_meta.push(None);
    }

    /// Queue a draw item with optional culling bounds and LOD chain.
    pub fn push_culled(
        &mut self,
        item: DrawItem3D,
        bounds: Option<Aabb3>,
        lod_chain: Option<LodChain3D>,
    ) {
        self.items.push(item);
        self.cull_meta.push(Some(CullMeta3D { bounds, lod_chain }));
    }

    /// Perform in-place Reverse-Z frustum culling, optional software occlusion
    /// culling, and LOD selection with zero heap allocations.
    pub fn cull_and_select_lod(
        &mut self,
        camera: &Camera3D,
        aspect: f32,
        occluder: Option<&SoftwareOccluder3D>,
        viewport_height: f32,
    ) -> CullStats3D {
        let vp = camera.view_projection(aspect);
        let frustum = Frustum3D::from_view_proj(vp);
        let mut stats = CullStats3D {
            tested: self.items.len(),
            ..CullStats3D::default()
        };
        let mut write = 0usize;
        for read in 0..self.items.len() {
            let meta = self.cull_meta.get(read).copied().flatten();
            if let Some(m) = meta
                && let Some(bounds) = m.bounds
            {
                if !frustum_intersects_aabb(&frustum, &bounds) {
                    stats.frustum_culled += 1;
                    continue;
                }
                if let Some(occ) = occluder
                    && occ.is_occluded(vp, &bounds)
                {
                    stats.occluded += 1;
                    continue;
                }
            }
            let mut item = self.items[read];
            if let Some(m) = meta
                && let Some(chain) = m.lod_chain
            {
                let (center, radius) = match m.bounds {
                    Some(b) => {
                        let e = b.extents();
                        (
                            b.center(),
                            0.5 * (e[0] * e[0] + e[1] * e[1] + e[2] * e[2]).sqrt(),
                        )
                    }
                    None => (
                        [
                            item.object.model[3][0],
                            item.object.model[3][1],
                            item.object.model[3][2],
                        ],
                        1.0,
                    ),
                };
                if let Some(selected) = select_lod(&chain, camera, center, radius, viewport_height)
                {
                    if selected != item.mesh {
                        stats.lod_switched += 1;
                    }
                    item.mesh = selected;
                }
            }
            self.items[write] = item;
            if write < self.cull_meta.len() && read < self.cull_meta.len() {
                self.cull_meta[write] = self.cull_meta[read];
            }
            write += 1;
        }
        self.items.truncate(write);
        self.cull_meta.truncate(write);
        stats.kept = write;
        stats
    }

    /// Append a hardware-instanced draw batch for `mesh` + `material`.
    pub fn push_instanced(
        &mut self,
        mesh: MeshSlice3D,
        material: MaterialId,
        instances: &[InstanceData3D],
        bounds_center: [f32; 3],
        cast_shadows: bool,
    ) {
        if instances.is_empty() {
            return;
        }
        let instance_start = self.instances.len() as u32;
        self.instances.extend_from_slice(instances);
        self.instanced.push(InstancedDraw3D {
            mesh,
            material,
            instance_start,
            instance_count: instances.len() as u32,
            bounds_center,
            cast_shadows,
        });
    }

    /// Items.
    pub fn items(&self) -> &[DrawItem3D] {
        &self.items
    }

    /// Instanced batches.
    pub fn instanced_batches(&self) -> &[InstancedDraw3D] {
        &self.instanced
    }

    /// Instance data.
    pub fn instance_data(&self) -> &[InstanceData3D] {
        &self.instances
    }

    pub(crate) fn sorted_entries(&self) -> &[SortedDrawEntry] {
        &self.sorted
    }

    /// Sort all queued draws in-place with zero heap allocations using
    /// `slice::sort_unstable_by_key`.
    pub fn sort_for_camera(
        &mut self,
        camera: &Camera3D,
        material_meta: impl Fn(MaterialId) -> (PassKind3D, bool),
    ) {
        self.sorted.clear();
        let fwd = camera.forward();
        let near = camera.near.max(0.0);
        let range = (camera.far - near).max(1e-3);
        let mut order = 0_u32;

        for (idx, item) in self.items.iter().enumerate() {
            let (pass, double_sided) = material_meta(item.material);
            let pos = [
                item.object.model[3][0],
                item.object.model[3][1],
                item.object.model[3][2],
            ];
            let view_z = item
                .depth_override
                .unwrap_or_else(|| view_depth(camera.eye, fwd, pos));
            let depth_q = quantize_depth(view_z, near, range);
            self.sorted.push(SortedDrawEntry {
                key: DrawSortKey::new(
                    pass,
                    false,
                    double_sided,
                    item.material,
                    item.mesh.mesh_id,
                    depth_q,
                    order,
                ),
                order,
                kind: DrawEntryKind::Single(idx as u32),
            });
            order += 1;
        }

        for (idx, batch) in self.instanced.iter().enumerate() {
            let (pass, double_sided) = material_meta(batch.material);
            let view_z = view_depth(camera.eye, fwd, batch.bounds_center);
            let depth_q = quantize_depth(view_z, near, range);
            self.sorted.push(SortedDrawEntry {
                key: DrawSortKey::new(
                    pass,
                    true,
                    double_sided,
                    batch.material,
                    batch.mesh.mesh_id,
                    depth_q,
                    order,
                ),
                order,
                kind: DrawEntryKind::Instanced(idx as u32),
            });
            order += 1;
        }

        self.sorted.sort_unstable_by_key(|e| (e.key, e.order));
    }
}

#[inline]
fn view_depth(eye: [f32; 3], forward: [f32; 3], pos: [f32; 3]) -> f32 {
    (pos[0] - eye[0]) * forward[0] + (pos[1] - eye[1]) * forward[1] + (pos[2] - eye[2]) * forward[2]
}

#[inline]
fn quantize_depth(view_z: f32, near: f32, range: f32) -> u16 {
    let t = ((view_z - near) / range).clamp(0.0, 1.0);
    (t * 65535.0) as u16
}
