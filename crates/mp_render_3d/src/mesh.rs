use bytemuck::{Pod, Zeroable};
use mp_render::{
    BufferDesc, BufferId, BufferUsage, GpuBackend, VertexAttributeDesc, VertexBufferLayoutDesc,
    VertexFormat, VertexStepMode,
};

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
/// Vertex3 d.
pub struct Vertex3D {
    /// Position.
    pub position: [f32; 3],
    /// Normal.
    pub normal: [f32; 3],
    /// UV.
    pub uv: [f32; 2],
    /// Packed RGBA vertex color (normalized `[0, 1]` in the shader).
    /// Defaults to opaque white `[255, 255, 255, 255]`.
    pub color: [u8; 4],
}

const _: () = assert!(core::mem::size_of::<Vertex3D>() == 36);

impl Vertex3D {
    /// White constant.
    pub const WHITE: [u8; 4] = [255, 255, 255, 255];

    /// Create a new instance.
    pub const fn new(position: [f32; 3], normal: [f32; 3], uv: [f32; 2]) -> Self {
        Self {
            position,
            normal,
            uv,
            color: Self::WHITE,
        }
    }

    /// Return a copy configured with color.
    pub const fn with_color(
        position: [f32; 3],
        normal: [f32; 3],
        uv: [f32; 2],
        color: [u8; 4],
    ) -> Self {
        Self {
            position,
            normal,
            uv,
            color,
        }
    }

    const ATTRIBUTES: [VertexAttributeDesc; 4] = [
        VertexAttributeDesc {
            format: VertexFormat::Float32x3,
            offset: 0,
            shader_location: 0,
        },
        VertexAttributeDesc {
            format: VertexFormat::Float32x3,
            offset: 12,
            shader_location: 1,
        },
        VertexAttributeDesc {
            format: VertexFormat::Float32x2,
            offset: 24,
            shader_location: 2,
        },
        VertexAttributeDesc {
            format: VertexFormat::Unorm8x4,
            offset: 32,
            shader_location: 3,
        },
    ];

    /// Vertex layout constant.
    pub const VERTEX_LAYOUT: VertexBufferLayoutDesc<'static> = VertexBufferLayoutDesc {
        array_stride: 36,
        step_mode: VertexStepMode::Vertex,
        attributes: &Self::ATTRIBUTES,
    };
}

/// GPU vertex + index buffers for an indexed triangle list.
pub struct Mesh3D {
    /// Vertex buffer.
    pub vertex_buffer: BufferId,
    /// Index buffer.
    pub index_buffer: BufferId,
    /// Vertex count.
    pub vertex_count: u32,
    /// Index count.
    pub index_count: u32,
    vertex_cap: usize,
    index_cap: usize,
    retired_buffers: Vec<BufferId>,
}

impl Mesh3D {
    /// Construct from raw.
    pub fn from_raw(backend: &mut dyn GpuBackend, vertices: &[Vertex3D], indices: &[u32]) -> Self {
        let vbytes = bytemuck::cast_slice(vertices);
        let ibytes = bytemuck::cast_slice(indices);
        let vertex_buffer = backend
            .create_buffer(&BufferDesc {
                label: "mp-3d-vertices",
                size: (vbytes.len() as u64).max(4),
                usage: BufferUsage::VERTEX | BufferUsage::COPY_DST,
            })
            .expect("3D vertex buffer creation");
        if !vbytes.is_empty() {
            backend
                .write_buffer_immediate(vertex_buffer, 0, vbytes)
                .expect("3D vertex upload");
        }
        let index_buffer = backend
            .create_buffer(&BufferDesc {
                label: "mp-3d-indices",
                size: (ibytes.len() as u64).max(4),
                usage: BufferUsage::INDEX | BufferUsage::COPY_DST,
            })
            .expect("3D index buffer creation");
        if !ibytes.is_empty() {
            backend
                .write_buffer_immediate(index_buffer, 0, ibytes)
                .expect("3D index upload");
        }
        Self {
            vertex_buffer,
            index_buffer,
            vertex_count: vertices.len() as u32,
            index_count: indices.len() as u32,
            vertex_cap: vertices.len(),
            index_cap: indices.len(),
            retired_buffers: Vec::new(),
        }
    }

    /// Replace mesh geometry in place, growing GPU buffers by powers of two
    /// only when the incoming slice exceeds current capacity.
    pub fn upload(
        &mut self,
        backend: &mut dyn GpuBackend,
        vertices: &[Vertex3D],
        indices: &[u32],
    ) -> Result<(), String> {
        if vertices.is_empty() || indices.is_empty() {
            return Err("mesh upload requires non-empty vertices and indices".to_owned());
        }
        let vlen = vertices.len();
        if indices.iter().any(|&idx| idx as usize >= vlen) {
            return Err("mesh upload index out of bounds".to_owned());
        }
        if vlen > self.vertex_cap {
            let next_cap = vlen.next_power_of_two();
            let buf = backend
                .create_buffer(&BufferDesc {
                    label: "mp-3d-vertices",
                    size: (next_cap * core::mem::size_of::<Vertex3D>()) as u64,
                    usage: BufferUsage::VERTEX | BufferUsage::COPY_DST,
                })
                .map_err(|e| e.to_string())?;
            let old = core::mem::replace(&mut self.vertex_buffer, buf);
            self.retired_buffers.push(old);
            self.vertex_cap = next_cap;
        }
        if indices.len() > self.index_cap {
            let next_cap = indices.len().next_power_of_two();
            let buf = backend
                .create_buffer(&BufferDesc {
                    label: "mp-3d-indices",
                    size: (next_cap * core::mem::size_of::<u32>()) as u64,
                    usage: BufferUsage::INDEX | BufferUsage::COPY_DST,
                })
                .map_err(|e| e.to_string())?;
            let old = core::mem::replace(&mut self.index_buffer, buf);
            self.retired_buffers.push(old);
            self.index_cap = next_cap;
        }
        backend
            .write_buffer_immediate(self.vertex_buffer, 0, bytemuck::cast_slice(vertices))
            .map_err(|e| e.to_string())?;
        backend
            .write_buffer_immediate(self.index_buffer, 0, bytemuck::cast_slice(indices))
            .map_err(|e| e.to_string())?;
        self.vertex_count = vlen as u32;
        self.index_count = indices.len() as u32;
        Ok(())
    }

    /// Vertex capacity.
    pub fn vertex_capacity(&self) -> usize {
        self.vertex_cap
    }

    /// Index capacity.
    pub fn index_capacity(&self) -> usize {
        self.index_cap
    }

    /// Borrow a lightweight `Copy` draw handle for [`crate::DrawList3D`].
    pub const fn slice(&self) -> MeshSlice3D {
        MeshSlice3D {
            vertex_buffer: self.vertex_buffer,
            index_buffer: self.index_buffer,
            vertex_count: self.vertex_count,
            index_count: self.index_count,
            mesh_id: mix_mesh_id(self.vertex_buffer, self.index_buffer),
        }
    }

    /// Destroy any vertex/index buffers superseded during prior `upload` calls.
    pub fn flush_retired(&mut self, backend: &mut dyn GpuBackend) {
        for buf in self.retired_buffers.drain(..) {
            backend.destroy_buffer(buf);
        }
    }

    pub(crate) fn drain_into(mut self, out: &mut Vec<BufferId>) {
        out.push(self.vertex_buffer);
        out.push(self.index_buffer);
        out.append(&mut self.retired_buffers);
    }

    /// Destroy.
    pub fn destroy(mut self, backend: &mut dyn GpuBackend) {
        self.flush_retired(backend);
        backend.destroy_buffer(self.vertex_buffer);
        backend.destroy_buffer(self.index_buffer);
    }
}

const fn mix_mesh_id(vb: BufferId, ib: BufferId) -> u64 {
    let mut z = (vb.index() as u64)
        ^ ((vb.generation().get() as u64) << 32)
        ^ (ib.index() as u64).rotate_left(17)
        ^ ((ib.generation().get() as u64) << 32).rotate_left(29);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// Lightweight zero-allocation draw handle extracted from [`Mesh3D::slice`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MeshSlice3D {
    /// Vertex buffer.
    pub vertex_buffer: BufferId,
    /// Index buffer.
    pub index_buffer: BufferId,
    /// Vertex count.
    pub vertex_count: u32,
    /// Index count.
    pub index_count: u32,
    /// Stable 64-bit mesh identifier hashed from vertex/index buffer handles.
    pub mesh_id: u64,
}

/// Procedural cube: 24 vertices (per-face normals), 36 indices, CCW outward.
///
/// The cube spans `-half_extent..=half_extent` on each axis, so its total side
/// length is `2.0 * half_extent`. Use [`cube_unit`] for a side-length-`1.0` cube.
pub fn cube(half_extent: f32) -> (Vec<Vertex3D>, Vec<u32>) {
    // (normal, u, v) with u x v == normal.
    const FACES: [([f32; 3], [f32; 3], [f32; 3]); 6] = [
        ([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]),
        ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]),
        ([0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]),
        ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]),
        ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
        ([0.0, 0.0, -1.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0]),
    ];
    const CORNERS: [(f32, f32, [f32; 2]); 4] = [
        (-1.0, -1.0, [0.0, 1.0]),
        (1.0, -1.0, [1.0, 1.0]),
        (1.0, 1.0, [1.0, 0.0]),
        (-1.0, 1.0, [0.0, 0.0]),
    ];
    let h = half_extent;
    let mut vertices = Vec::with_capacity(24);
    let mut indices = Vec::with_capacity(36);
    for (normal, u, v) in FACES {
        let base = vertices.len() as u32;
        for (su, sv, uv) in CORNERS {
            let position = [
                (normal[0] + su * u[0] + sv * v[0]) * h,
                (normal[1] + su * u[1] + sv * v[1]) * h,
                (normal[2] + su * u[2] + sv * v[2]) * h,
            ];
            vertices.push(Vertex3D::new(position, normal, uv));
        }
        indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    (vertices, indices)
}

/// Procedural unit cube spanning `-0.5..=0.5` on every axis (side length `1.0`).
pub fn cube_unit() -> crate::mesh_io::MeshData {
    let (vertices, indices) = cube(0.5);
    crate::mesh_io::MeshData { vertices, indices }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cube_has_expected_counts_and_unit_normals() {
        let (vertices, indices) = cube(1.0);
        assert_eq!(vertices.len(), 24);
        assert_eq!(indices.len(), 36);
        for vertex in &vertices {
            let n = vertex.normal;
            let len = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            assert!((len - 1.0).abs() < 1e-6);
        }
        assert_eq!(core::mem::size_of::<Vertex3D>(), 36);
    }

    #[test]
    fn cube_triangles_wind_counter_clockwise_outward() {
        let (vertices, indices) = cube(1.0);
        for tri in indices.chunks(3) {
            let p0 = vertices[tri[0] as usize].position;
            let p1 = vertices[tri[1] as usize].position;
            let p2 = vertices[tri[2] as usize].position;
            let a = [p1[0] - p0[0], p1[1] - p0[1], p1[2] - p0[2]];
            let b = [p2[0] - p0[0], p2[1] - p0[1], p2[2] - p0[2]];
            let c = [
                a[1] * b[2] - a[2] * b[1],
                a[2] * b[0] - a[0] * b[2],
                a[0] * b[1] - a[1] * b[0],
            ];
            let n = vertices[tri[0] as usize].normal;
            assert!(c[0] * n[0] + c[1] * n[1] + c[2] * n[2] > 0.0);
        }
    }

    #[test]
    fn cube_unit_spans_minus_half_to_plus_half() {
        let data = cube_unit();
        assert_eq!(data.vertices.len(), 24);
        assert_eq!(data.indices.len(), 36);
        let (mut min, mut max) = ([f32::INFINITY; 3], [f32::NEG_INFINITY; 3]);
        for v in &data.vertices {
            for i in 0..3 {
                min[i] = min[i].min(v.position[i]);
                max[i] = max[i].max(v.position[i]);
            }
        }
        assert_eq!(min, [-0.5, -0.5, -0.5]);
        assert_eq!(max, [0.5, 0.5, 0.5]);
    }
}
