//! Deterministic, allocation-free 2D broadphase over [`mp_ecs::MpWorld`].
//!
//! Colliders are walked in ascending [`StableId`] order, packed into one fixed
//! uniform grid built from pre-allocated buffers, and queried through
//! caller-supplied output vectors. Nothing here allocates after construction,
//! and every output is sorted so two runs never disagree.

use mp_core::{Aabb2d, StableId};
use mp_ecs::MpWorld;
use mp_schema::{Collider2d, ColliderShape2d, Transform};

mod ccd;
mod diagnostics;
mod grid;
mod query;
mod steering;

pub use ccd::{BouncePoint, EntitySweepHit};
pub use query::{EntityRayHit, OverlapPair};
pub use steering::{SeparationConfig, WaypointFlowConfig, lane_flow_steering};

/// Largest number of colliders a single world may hold.
pub const MAX_COLLIDERS: usize = 1024;
/// Largest number of grid entries (one per cell a collider touches).
pub const MAX_CELL_ENTRIES: usize = 8192;
/// Direct-indexed bucket count; must be a power of two.
pub const GRID_TABLE_SIZE: usize = 8192;
/// Length of one grid cell, in world units.
pub const CELL_SIZE: f32 = 128.0;
/// Oversized colliders kept outside the grid.
pub const MAX_OVERFLOW: usize = 64;
/// Cells a collider may occupy before it moves to the overflow list.
pub const MAX_CELLS_PER_COLLIDER: u32 = 256;
/// Bitset words for [`MAX_COLLIDERS`] dedup.
pub const BITSET_WORDS: usize = MAX_COLLIDERS / 64;

/// One collider as the broadphase stores it.
#[derive(Clone, Copy, Debug)]
pub struct Entry {
    /// Identifier.
    pub id: StableId,
    /// Center.
    pub center: [f32; 2],
    /// Shape.
    pub shape: ColliderShape2d,
    /// Scale.
    pub scale: [f32; 2],
    /// Layer.
    pub layer: u32,
    /// Mask.
    pub mask: u32,
    /// Is trigger.
    pub is_trigger: bool,
    /// World-space axis-aligned bounds used by every query.
    pub bounds: Aabb2d,
    /// Whether overflow is enabled.
    pub overflow: bool,
}

impl Entry {
    const EMPTY: Self = Self {
        id: StableId::new(0),
        center: [0.0, 0.0],
        shape: ColliderShape2d::Circle { radius: 0.0 },
        scale: [1.0, 1.0],
        layer: 0,
        mask: 0,
        is_trigger: false,
        bounds: Aabb2d {
            min: [0.0, 0.0],
            max: [0.0, 0.0],
        },
        overflow: false,
    };

    /// World-space circle for a circle collider, `None` for a box.
    fn as_circle(&self) -> Option<mp_core::Circle2d> {
        match self.shape {
            ColliderShape2d::Circle { radius } => {
                let scale = self.scale[0].abs().max(self.scale[1].abs());
                Some(mp_core::Circle2d::new(self.center, radius * scale))
            }
            ColliderShape2d::Aabb { .. } => None,
        }
    }
}

/// Fixed-capacity collision world.
///
/// Allocation happens once in [`CollisionWorld::new`]; `rebuild` and every
/// query stay at zero heap bytes.
pub struct CollisionWorld {
    entries: Box<[Entry]>,
    /// Bucket heads, `-1` for empty; a direct index, never probed.
    heads: Box<[i32]>,
    node_entry: Box<[u32]>,
    node_next: Box<[i32]>,
    overflow: Box<[u32]>,
    len: usize,
    nodes_used: usize,
    overflow_len: usize,
    dropped: u32,
}

impl Default for CollisionWorld {
    fn default() -> Self {
        Self::new()
    }
}

impl core::fmt::Debug for CollisionWorld {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("CollisionWorld")
            .field("len", &self.len)
            .field("nodes_used", &self.nodes_used)
            .field("overflow_len", &self.overflow_len)
            .field("dropped", &self.dropped)
            .finish()
    }
}

impl CollisionWorld {
    /// Allocate the fixed buffers. No further allocation happens afterwards.
    pub fn new() -> Self {
        Self {
            entries: vec![Entry::EMPTY; MAX_COLLIDERS].into_boxed_slice(),
            heads: vec![-1i32; GRID_TABLE_SIZE].into_boxed_slice(),
            node_entry: vec![0u32; MAX_CELL_ENTRIES].into_boxed_slice(),
            node_next: vec![-1i32; MAX_CELL_ENTRIES].into_boxed_slice(),
            overflow: vec![0u32; MAX_OVERFLOW].into_boxed_slice(),
            len: 0,
            nodes_used: 0,
            overflow_len: 0,
            dropped: 0,
        }
    }

    /// Number of colliders currently indexed.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Return `true` when empty.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Colliders that could not be stored because a capacity was reached.
    ///
    /// A non-zero value is a configuration error, never a silent miss.
    pub fn dropped(&self) -> u32 {
        self.dropped
    }

    /// Entry.
    pub fn entry(&self, index: usize) -> Option<&Entry> {
        self.entries.get(index).filter(|_| index < self.len)
    }

    /// Rebuild the grid directly from `app`'s [`MpWorld`] in ascending `StableId` order.
    pub fn rebuild_from_app(&mut self, app: &crate::GameApp) {
        self.rebuild(app.mp_world());
    }

    /// Rebuild the grid from `world` in ascending `StableId` order.
    pub fn rebuild(&mut self, world: &MpWorld) {
        self.len = 0;
        self.nodes_used = 0;
        self.overflow_len = 0;
        self.dropped = 0;
        self.heads.fill(-1);
        for id in world.ids() {
            let Some(entity) = world.entity(id) else {
                continue;
            };
            let Some(transform) = crate::hierarchy::world_transform(world, id) else {
                continue;
            };
            let Ok(collider) = world.world().get::<&Collider2d>(entity) else {
                continue;
            };
            self.push(id, &transform, &collider);
        }
    }

    fn push(&mut self, id: StableId, transform: &Transform, collider: &Collider2d) {
        if self.len >= MAX_COLLIDERS {
            self.dropped += 1;
            return;
        }
        let (sin, cos) = mp_core::sin_cos_rad(transform.rot);
        let scale = [transform.scale_x, transform.scale_y];
        let offset = [collider.offset[0] * scale[0], collider.offset[1] * scale[1]];
        let center = [
            transform.x + cos * offset[0] - sin * offset[1],
            transform.y + sin * offset[0] + cos * offset[1],
        ];
        let bounds = match collider.shape {
            ColliderShape2d::Aabb { half_extents } => {
                let hx = half_extents[0].abs() * scale[0].abs();
                let hy = half_extents[1].abs() * scale[1].abs();
                Aabb2d::from_center_half(
                    center,
                    [
                        cos.abs() * hx + sin.abs() * hy,
                        sin.abs() * hx + cos.abs() * hy,
                    ],
                )
            }
            ColliderShape2d::Circle { radius } => {
                let r = radius.abs() * scale[0].abs().max(scale[1].abs());
                Aabb2d::from_center_half(center, [r, r])
            }
        };
        let index = self.len;
        self.entries[index] = Entry {
            id,
            center,
            shape: collider.shape,
            scale,
            layer: collider.layer,
            mask: collider.mask,
            is_trigger: collider.is_trigger,
            bounds,
            overflow: false,
        };
        if self.insert(index) {
            self.len += 1;
        } else {
            self.dropped += 1;
            self.entries[index] = Entry::EMPTY;
        }
    }
}
