//! Zero-allocation indexed 2D polygon mesh batch, 16-byte aligned and GLES3-safe.

use mp_core::geom::triangulate_ear_clip;

/// One 32-byte, 16-byte-aligned vertex for 2D polygons, ribbons, and plotters.
#[repr(C, align(16))]
#[derive(Copy, Clone, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct PolygonVertex {
    /// Position.
    pub pos: [f32; 2],
    /// UV.
    pub uv: [f32; 2],
    /// Color.
    pub color: [f32; 4],
}

const _: () = assert!(core::mem::size_of::<PolygonVertex>() == 32);
const _: () = assert!(core::mem::align_of::<PolygonVertex>() == 16);

impl PolygonVertex {
    /// Vertex layout constant.
    pub const VERTEX_LAYOUT: mp_render::VertexBufferLayoutDesc<'static> =
        mp_render::VertexBufferLayoutDesc {
            array_stride: core::mem::size_of::<PolygonVertex>() as u64,
            step_mode: mp_render::VertexStepMode::Vertex,
            attributes: &[
                mp_render::VertexAttributeDesc {
                    offset: 0,
                    shader_location: 0,
                    format: mp_render::VertexFormat::Float32x2,
                },
                mp_render::VertexAttributeDesc {
                    offset: 8,
                    shader_location: 1,
                    format: mp_render::VertexFormat::Float32x2,
                },
                mp_render::VertexAttributeDesc {
                    offset: 16,
                    shader_location: 2,
                    format: mp_render::VertexFormat::Float32x4,
                },
            ],
        };

    /// Create a new instance.
    pub const fn new(pos: [f32; 2], color: [f32; 4]) -> Self {
        Self {
            pos,
            uv: [0.0, 0.0],
            color,
        }
    }
}

#[inline]
pub(crate) fn finite2(p: [f32; 2]) -> bool {
    p[0].is_finite() && p[1].is_finite()
}

#[inline]
pub(crate) fn finite4(c: [f32; 4]) -> bool {
    c[0].is_finite() && c[1].is_finite() && c[2].is_finite() && c[3].is_finite()
}

/// Reusable indexed triangle batch for arbitrary 2D polygons, ribbons, and plots.
///
/// Once warmed via [`PolygonBatch::with_capacity`], building geometry performs
/// zero heap allocations.
#[derive(Clone, Debug, Default)]
pub struct PolygonBatch {
    vertices: Vec<PolygonVertex>,
    indices: Vec<u32>,
    work_indices: Vec<usize>,
    work_tris: Vec<[usize; 3]>,
}

impl PolygonBatch {
    /// Create a new instance.
    pub fn new() -> Self {
        Self::default()
    }

    /// Return a copy configured with capacity.
    pub fn with_capacity(max_verts: usize, max_indices: usize) -> Self {
        Self {
            vertices: Vec::with_capacity(max_verts),
            indices: Vec::with_capacity(max_indices),
            work_indices: Vec::with_capacity(64),
            work_tris: Vec::with_capacity(64),
        }
    }

    /// Clear all stored entries.
    pub fn clear(&mut self) {
        self.vertices.clear();
        self.indices.clear();
    }

    /// Return `true` when empty.
    pub fn is_empty(&self) -> bool {
        self.indices.is_empty()
    }

    /// Vertices.
    pub fn vertices(&self) -> &[PolygonVertex] {
        &self.vertices
    }

    /// Indices.
    pub fn indices(&self) -> &[u32] {
        &self.indices
    }

    /// Push vertex.
    pub fn push_vertex(&mut self, v: PolygonVertex) -> Option<u32> {
        if !finite2(v.pos) || !finite4(v.color) {
            return None;
        }
        let idx = u32::try_from(self.vertices.len()).ok()?;
        self.vertices.push(v);
        Some(idx)
    }

    /// Push triangle.
    pub fn push_triangle(&mut self, a: [f32; 2], b: [f32; 2], c: [f32; 2], color: [f32; 4]) {
        if !finite2(a) || !finite2(b) || !finite2(c) || !finite4(color) {
            return;
        }
        let Ok(base) = u32::try_from(self.vertices.len()) else {
            return;
        };
        self.vertices.push(PolygonVertex::new(a, color));
        self.vertices.push(PolygonVertex::new(b, color));
        self.vertices.push(PolygonVertex::new(c, color));
        self.indices.extend_from_slice(&[base, base + 1, base + 2]);
    }

    /// Push quad.
    pub fn push_quad(
        &mut self,
        a: PolygonVertex,
        b: PolygonVertex,
        c: PolygonVertex,
        d: PolygonVertex,
    ) {
        if !finite2(a.pos)
            || !finite2(b.pos)
            || !finite2(c.pos)
            || !finite2(d.pos)
            || !finite4(a.color)
            || !finite4(b.color)
            || !finite4(c.color)
            || !finite4(d.color)
        {
            return;
        }
        let Ok(base) = u32::try_from(self.vertices.len()) else {
            return;
        };
        self.vertices.extend_from_slice(&[a, b, c, d]);
        self.indices
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    /// Push a convex polygon as a triangle fan. Guards `< 3` vertices and non-finite inputs.
    pub fn push_convex_fan(&mut self, pts: &[[f32; 2]], color: [f32; 4]) {
        if pts.len() < 3 || !finite4(color) || pts.iter().any(|&p| !finite2(p)) {
            return;
        }
        let Ok(base) = u32::try_from(self.vertices.len()) else {
            return;
        };
        for &p in pts {
            self.vertices.push(PolygonVertex::new(p, color));
        }
        for i in 1..(pts.len() - 1) {
            self.indices
                .extend_from_slice(&[base, base + i as u32, base + i as u32 + 1]);
        }
    }

    /// Push a simple (possibly concave) polygon using ear-clipping triangulation.
    /// Reuses internal scratch buffers for zero allocations after warmup.
    pub fn push_polygon(&mut self, pts: &[[f32; 2]], color: [f32; 4]) {
        let n = pts.len();
        if n < 3 || !finite4(color) || pts.iter().any(|&p| !finite2(p)) {
            return;
        }
        if self.work_indices.len() < n {
            self.work_indices.resize(n, 0);
        }
        let need_tris = n - 2;
        if self.work_tris.len() < need_tris {
            self.work_tris.resize(need_tris, [0, 0, 0]);
        }
        let count = triangulate_ear_clip(
            pts,
            &mut self.work_indices[..n],
            &mut self.work_tris[..need_tris],
        );
        if count == 0 {
            return;
        }
        let Ok(base) = u32::try_from(self.vertices.len()) else {
            return;
        };
        for &p in pts {
            self.vertices.push(PolygonVertex::new(p, color));
        }
        for tri in &self.work_tris[..count] {
            self.indices.extend_from_slice(&[
                base + tri[0] as u32,
                base + tri[1] as u32,
                base + tri[2] as u32,
            ]);
        }
    }
}
