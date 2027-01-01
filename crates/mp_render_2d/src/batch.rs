//! Reusable quad batching with deterministic draw splitting.
//!
//! [`QuadBatch`] owns its instances, stable-merge-sort scratch, and draw-range
//! vectors. Call [`QuadBatch::with_capacity`] and perform one warmup
//! [`QuadBatch::build`] / [`QuadBatch::sort`] so `scratch` and `ranges` hold
//! the required capacity; subsequent frames perform no heap allocation. Equal
//! sort keys retain submission order.

use crate::blend::BlendMode2D;
use crate::quad::QuadInstance;

/// One contiguous instanced draw over a sorted [`QuadBatch`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawRange {
    /// Start.
    pub start: u32,
    /// Count.
    pub count: u32,
    /// Atlas identifier.
    pub atlas_id: u32,
    /// Mode.
    pub mode: u32,
    /// Blend.
    pub blend: BlendMode2D,
}

/// A reusable, deterministically sorted instance list.
#[derive(Clone, Debug, Default)]
pub struct QuadBatch {
    instances: Vec<QuadInstance>,
    scratch: Vec<QuadInstance>,
    ranges: Vec<DrawRange>,
    dirty: bool,
}

impl QuadBatch {
    /// Create a new instance.
    pub fn new() -> Self {
        Self::default()
    }

    /// Preallocate instance and sort scratch storage. Draw ranges are also
    /// reserved for a reasonable number of atlas/mode transitions.
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            instances: Vec::with_capacity(capacity),
            scratch: Vec::with_capacity(capacity),
            ranges: Vec::with_capacity(64),
            dirty: false,
        }
    }

    /// Clear all stored entries.
    pub fn clear(&mut self) {
        self.instances.clear();
        self.ranges.clear();
        self.dirty = true;
    }

    /// Push.
    pub fn push(&mut self, quad: QuadInstance) {
        self.instances.push(quad);
        self.dirty = true;
    }

    /// Extend.
    pub fn extend<I>(&mut self, quads: I)
    where
        I: IntoIterator<Item = QuadInstance>,
    {
        self.instances.extend(quads);
        self.dirty = true;
    }

    /// Return the number of items.
    pub fn len(&self) -> usize {
        self.instances.len()
    }

    /// Return `true` when empty.
    pub fn is_empty(&self) -> bool {
        self.instances.is_empty()
    }

    /// Instances.
    pub fn instances(&self) -> &[QuadInstance] {
        &self.instances
    }

    /// Instances mut.
    pub fn instances_mut(&mut self) -> &mut [QuadInstance] {
        self.dirty = true;
        &mut self.instances
    }

    /// Mutable access to the backing vector (text emission appends to it).
    pub fn instances_vec_mut(&mut self) -> &mut Vec<QuadInstance> {
        self.dirty = true;
        &mut self.instances
    }

    /// Stable sort by `(z_layer, atlas_id, mode, blend_mode)` using reusable scratch.
    pub fn sort(&mut self) {
        stable_sort(&mut self.instances, &mut self.scratch);
        self.dirty = true;
    }

    /// Sort instances by `(z_layer, atlas_id, mode, blend_mode)` and rebuild
    /// contiguous draw ranges in reused storage (after warmup).
    pub fn build(&mut self) {
        stable_sort(&mut self.instances, &mut self.scratch);
        self.ranges.clear();
        let mut iter = self.instances.iter().enumerate();
        if let Some((index, first)) = iter.next() {
            let mut current = DrawRange {
                start: index as u32,
                count: 1,
                atlas_id: first.atlas_id(),
                mode: first.mode(),
                blend: first.blend_mode(),
            };
            for (index, quad) in iter {
                if quad.atlas_id() == current.atlas_id
                    && quad.mode() == current.mode
                    && quad.blend_mode() == current.blend
                {
                    current.count += 1;
                } else {
                    self.ranges.push(current);
                    current = DrawRange {
                        start: index as u32,
                        count: 1,
                        atlas_id: quad.atlas_id(),
                        mode: quad.mode(),
                        blend: quad.blend_mode(),
                    };
                }
            }
            self.ranges.push(current);
        }
        self.dirty = false;
    }

    /// Contiguous ranges, rebuilding only when the instances changed.
    pub fn draw_ranges(&mut self) -> &[DrawRange] {
        if self.dirty {
            self.build();
        }
        &self.ranges
    }
}

fn stable_sort(instances: &mut [QuadInstance], scratch: &mut Vec<QuadInstance>) {
    if instances.len() < 2 {
        return;
    }
    scratch.clear();
    scratch.extend_from_slice(instances);
    let len = instances.len();
    let mut width = 1usize;
    while width < len {
        let mut start = 0usize;
        while start < len {
            let middle = (start + width).min(len);
            let end = (start + width.saturating_mul(2)).min(len);
            let (mut left, mut right) = (start, middle);
            for output in &mut instances[start..end] {
                let take_left = right >= end
                    || (left < middle && compare(&scratch[left], &scratch[right]).is_le());
                if take_left {
                    *output = scratch[left];
                    left += 1;
                } else {
                    *output = scratch[right];
                    right += 1;
                }
            }
            start = end;
        }
        scratch.copy_from_slice(instances);
        width = width.saturating_mul(2);
    }
}

fn compare(a: &QuadInstance, b: &QuadInstance) -> std::cmp::Ordering {
    a.z_layer()
        .total_cmp(&b.z_layer())
        .then_with(|| a.depth_hint().cmp(&b.depth_hint()))
        .then_with(|| a.atlas_id().cmp(&b.atlas_id()))
        .then_with(|| a.mode().cmp(&b.mode()))
        .then_with(|| a.blend_mode().cmp(&b.blend_mode()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quad::{QUAD_MODE_MSDF, QUAD_MODE_NINE_SLICE, QUAD_MODE_SDF, QUAD_MODE_SPRITE};

    fn sprite(atlas: u32, z: f32) -> QuadInstance {
        QuadInstance::sprite([0.0, 0.0], [1.0, 1.0], 0.0, [0.0; 4], [1.0; 4], atlas, z)
    }

    fn msdf(atlas: u32, z: f32) -> QuadInstance {
        QuadInstance::msdf(
            [0.0, 0.0],
            [1.0, 1.0],
            0.0,
            [0.0; 4],
            [1.0; 4],
            atlas,
            4.0,
            z,
        )
    }

    #[test]
    fn stable_sort_orders_by_layer_then_atlas_then_mode() {
        let mut batch = QuadBatch::new();
        batch.push(sprite(2, 1.0));
        batch.push(sprite(1, 0.0));
        batch.push(msdf(1, 0.0));
        batch.push(sprite(1, 0.0));
        batch.sort();
        let keys: Vec<_> = batch
            .instances()
            .iter()
            .map(|quad| (quad.atlas_id(), quad.mode()))
            .collect();
        assert_eq!(
            keys,
            vec![
                (1, QUAD_MODE_SPRITE),
                (1, QUAD_MODE_SPRITE),
                (1, QUAD_MODE_MSDF),
                (2, QUAD_MODE_SPRITE),
            ]
        );
    }

    #[test]
    fn draw_ranges_split_only_on_atlas_or_mode() {
        let mut batch = QuadBatch::new();
        batch.push(sprite(1, 0.0));
        batch.push(sprite(1, 0.0));
        batch.push(msdf(1, 0.0));
        batch.push(sprite(2, 0.0));
        let ranges = batch.draw_ranges();
        assert_eq!(ranges.len(), 3);
        assert_eq!(ranges[0].count, 2);
        assert_eq!(ranges[1].mode, QUAD_MODE_MSDF);
        assert_eq!(ranges[2].atlas_id, 2);
    }

    #[test]
    fn empty_batch_has_no_ranges() {
        let mut batch = QuadBatch::new();
        assert!(batch.draw_ranges().is_empty());
    }

    #[test]
    fn nine_slice_and_sdf_layers_are_read_from_the_right_fields() {
        let mut batch = QuadBatch::new();
        batch.push(QuadInstance::nine_slice(
            [0.0, 0.0],
            [2.0, 2.0],
            0.0,
            [0.0; 4],
            [0.0; 4],
            [0.0; 4],
            [1.0; 4],
            0,
            -1.0,
        ));
        batch.push(QuadInstance::circle([0.0, 0.0], 1.0, [1.0; 4]).with_z_layer(2.0));
        batch.sort();
        assert_eq!(batch.instances()[0].mode(), QUAD_MODE_NINE_SLICE);
        assert_eq!(batch.instances()[1].mode(), QUAD_MODE_SDF);
    }

    #[test]
    fn depth_hint_interleaves_atlases_and_additive_routes_blend() {
        let mut a = sprite(2, 0.0).with_depth_hint(-5);
        a.set_blend_mode(BlendMode2D::Additive);
        let b = sprite(1, 0.0).with_depth_hint(10);
        let mut batch = QuadBatch::new();
        batch.push(b);
        batch.push(a);
        batch.sort();
        assert_eq!(batch.instances()[0].atlas_id(), 2);
        assert_eq!(batch.instances()[0].blend_mode(), BlendMode2D::Additive);
        assert_eq!(batch.instances()[1].atlas_id(), 1);
    }
}
