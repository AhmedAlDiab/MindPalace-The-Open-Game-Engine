use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Pod, Zeroable)]
pub struct Vertex3D {
    pub position: [f32; 3],
    pub normal: [f32; 3],
    pub uv: [f32; 2],
    /// Packed RGBA vertex color (normalized `[0, 1]` in the shader).
    /// Defaults to opaque white `[255, 255, 255, 255]`.
    pub color: [u8; 4],
}

const _: () = assert!(core::mem::size_of::<Vertex3D>() == 36);

impl Vertex3D {
    pub const WHITE: [u8; 4] = [255, 255, 255, 255];

    pub const fn new(position: [f32; 3], normal: [f32; 3], uv: [f32; 2]) -> Self {
        Self {
            position,
            normal,
            uv,
            color: Self::WHITE,
        }
    }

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

    const ATTRIBUTES: [wgpu::VertexAttribute; 4] = [
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x3,
            offset: 0,
            shader_location: 0,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x3,
            offset: 12,
            shader_location: 1,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Float32x2,
            offset: 24,
            shader_location: 2,
        },
        wgpu::VertexAttribute {
            format: wgpu::VertexFormat::Unorm8x4,
            offset: 32,
            shader_location: 3,
        },
    ];

    pub const LAYOUT: wgpu::VertexBufferLayout<'static> = wgpu::VertexBufferLayout {
        array_stride: 36,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &Self::ATTRIBUTES,
    };
}

/// GPU vertex + index buffers for an indexed triangle list.
pub struct Mesh3D {
    pub vertex_buffer: wgpu::Buffer,
    pub index_buffer: wgpu::Buffer,
    pub vertex_count: u32,
    pub index_count: u32,
    vertex_cap: usize,
    index_cap: usize,
}

impl Mesh3D {
    pub fn from_raw(device: &wgpu::Device, vertices: &[Vertex3D], indices: &[u32]) -> Self {
        let vertex_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mp-3d-vertices"),
            contents: bytemuck::cast_slice(vertices),
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
        });
        let index_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("mp-3d-indices"),
            contents: bytemuck::cast_slice(indices),
            usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
        });
        Self {
            vertex_buffer,
            index_buffer,
            vertex_count: vertices.len() as u32,
            index_count: indices.len() as u32,
            vertex_cap: vertices.len(),
            index_cap: indices.len(),
        }
    }

    /// Replace mesh geometry in place, growing GPU buffers by powers of two
    /// only when the incoming slice exceeds current capacity.
    pub fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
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
            self.vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("mp-3d-vertices"),
                size: (next_cap * core::mem::size_of::<Vertex3D>()) as u64,
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.vertex_cap = next_cap;
        }
        if indices.len() > self.index_cap {
            let next_cap = indices.len().next_power_of_two();
            self.index_buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("mp-3d-indices"),
                size: (next_cap * core::mem::size_of::<u32>()) as u64,
                usage: wgpu::BufferUsages::INDEX | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            self.index_cap = next_cap;
        }
        queue.write_buffer(&self.vertex_buffer, 0, bytemuck::cast_slice(vertices));
        queue.write_buffer(&self.index_buffer, 0, bytemuck::cast_slice(indices));
        self.vertex_count = vlen as u32;
        self.index_count = indices.len() as u32;
        Ok(())
    }

    pub fn vertex_capacity(&self) -> usize {
        self.vertex_cap
    }

    pub fn index_capacity(&self) -> usize {
        self.index_cap
    }
}

/// Procedural cube: 24 vertices (per-face normals), 36 indices, CCW outward.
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
}
