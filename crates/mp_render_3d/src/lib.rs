//! GLES3-safe depth-buffered 3D rendering: vertex/index/uniform buffers only.
pub mod camera;
pub mod capabilities;
mod depth;
pub mod mesh;
pub mod mesh_io;
pub mod pipeline;
pub mod renderer;
pub mod shader;
pub mod textured;
pub mod uniforms;

pub use camera::{Camera3D, Projection3D, look_at, mat_mul, orthographic, perspective, rotation_y};
pub use capabilities::{BASELINE_3D_TEXTURE_FORMAT, validate_baseline_3d};
pub use mesh::{Mesh3D, Vertex3D, cube};
pub use mesh_io::{
    MAX_MESH_INDICES, MAX_MESH_VERTICES, MESH_MAGIC, MESH_VERSION, MeshData, encode_mesh_bytes,
    load_mesh_bytes, parse_mesh_bytes,
};
pub use pipeline::Pipeline3D;
pub use renderer::{DepthOps3D, Renderer3D};
pub use shader::DEFAULT_3D_SHADER;
pub use textured::{DEFAULT_3D_TEXTURED_SHADER, Pipeline3DConfig, Texture3D};
pub use uniforms::{DirectionalLight, ObjectUniform, SceneUniform, normal_matrix_from_model};
