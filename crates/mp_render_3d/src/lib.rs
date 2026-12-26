//! GLES3-safe depth-buffered 3D rendering: vertex/index/uniform buffers only.
pub mod camera;
pub mod capabilities;
pub mod csm;
mod csm_pass;
mod depth;
pub mod draw_list;
pub mod lights;
pub mod material;
pub mod mesh;
pub mod mesh_io;
mod msaa;
mod multi_draw_helpers;
mod multi_draw_pipelines;
mod multi_draw_state;
pub mod pipeline;
pub mod renderer;
mod renderer_draw;
pub mod shader;
mod shader_lighting;
pub mod shader_modules;
pub mod textured;
pub mod uniforms;
pub mod wgsl_preprocess;

pub use camera::{
    Camera3D, Projection3D, look_at, mat_mul, orthographic, orthographic_standard_z, perspective,
    rotation_y,
};
pub use capabilities::{BASELINE_3D_TEXTURE_FORMAT, validate_baseline_3d};
pub use csm::{CsmCascades, compute_cascade_splits, compute_cascades};
pub use draw_list::{DrawItem3D, DrawList3D, DrawSortKey, InstancedDraw3D};
pub use lights::{
    CsmConfig, DirectionalLight3D, GpuLight3D, LightRig3D, LightingUniform, MAX_CSM_CASCADES,
    MAX_LOCAL_LIGHTS, PointLight3D, SpotLight3D,
};
pub use material::{
    InstanceData3D, Material3D, MaterialDesc3D, MaterialId, MaterialUniform, MeshLayout3D,
    PassKind3D, VertexSemantic3D,
};
pub use mesh::{Mesh3D, MeshSlice3D, Vertex3D, cube};
pub use mesh_io::{
    MAX_MESH_INDICES, MAX_MESH_VERTICES, MESH_MAGIC, MESH_VERSION, MeshData, encode_mesh_bytes,
    load_mesh_bytes, parse_mesh_bytes,
};
pub use pipeline::{DEPTH_CLEAR_VALUE, DEPTH_COMPARE, DEPTH_FORMAT, Pipeline3D};
pub use renderer::{DepthOps3D, Renderer3D};
pub use shader::DEFAULT_3D_SHADER;
pub use textured::{DEFAULT_3D_TEXTURED_SHADER, Pipeline3DConfig, Texture3D};
pub use uniforms::{DirectionalLight, ObjectUniform, SceneUniform, normal_matrix_from_model};
pub use wgsl_preprocess::{
    MAX_INCLUDE_DEPTH, PreprocessError, PreprocessedWgsl, SourceLocation, SourceSpan,
    WgslPreprocessor, WgslSourceMap,
};
