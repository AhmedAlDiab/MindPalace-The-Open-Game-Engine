//! GLES3-safe depth-buffered 3D rendering: vertex/index/uniform buffers only.
//!
//! Primary types: [`Renderer3D`], [`Camera3D`], [`Mesh3D`], [`Material3D`],
//! [`LightRig3D`], and [`Pipeline3D`].
//!
//! See the [MindPalace Wiki](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/wiki) and [`llms.txt`](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/blob/main/llms.txt).
#![deny(missing_docs)]

pub mod animation;
pub mod camera;
#[path = "camera_project.rs"]
mod camera_project;
pub mod camera_rig;
pub mod capabilities;
pub mod csm;
mod csm_pass;
pub mod culling;
mod depth;
pub mod draw_list;
pub mod ktx2_load;
pub mod lights;
pub mod lod;
pub mod material;
/// Mesh module.
pub mod mesh;
pub mod mesh_io;
pub mod morph;
pub mod mpm2;
mod mpm2_sections;
mod msaa;
mod msaa_blit;
mod multi_draw_helpers;
mod multi_draw_pipelines;
mod multi_draw_state;
/// Pipeline module.
pub mod pipeline;
/// Renderer module.
pub mod renderer;
mod renderer_draw;
/// Shader module.
pub mod shader;
mod shader_lighting;
pub mod shader_modules;
pub mod skinning;
pub mod spring_arm;
pub mod textured;
/// Uniforms module.
pub mod uniforms;
pub mod wgsl_preprocess;

pub use animation::{
    AnimationChannel3D, AnimationClip3D, AnimationPlayer3D, ChannelPath3D, Interpolation3D,
    sample_clip_into,
};
pub use camera::{
    Camera3D, IDENTITY, Mat4, Projection3D, look_at, mat_mul, orthographic,
    orthographic_standard_z, perspective, rotation_x, rotation_y, rotation_z, scale, translation,
};
pub use camera_rig::Camera3DRig;
pub use capabilities::{BASELINE_3D_TEXTURE_FORMAT, validate_baseline_3d};
pub use csm::{CsmCascades, compute_cascade_splits, compute_cascades};
pub use csm_pass::MAX_SINGLE_SHADOW_CASTERS;
pub use culling::{
    Frustum3D, OCCLUDER_HEIGHT, OCCLUDER_WIDTH, SoftwareOccluder3D, frustum_intersects_aabb,
    frustum_intersects_sphere,
};
pub use draw_list::{CullStats3D, DrawItem3D, DrawList3D, DrawSortKey, InstancedDraw3D};
#[cfg(feature = "basis-transcode")]
pub use ktx2_load::load_basis_bytes;
pub use ktx2_load::{LoadedTexture3D, load_ktx2_bytes};
pub use lights::{
    CsmConfig, DirectionalLight3D, GpuLight3D, LightRig3D, LightingUniform, MAX_CSM_CASCADES,
    MAX_LOCAL_LIGHTS, PointLight3D, SpotLight3D,
};
pub use lod::{LodChain3D, MAX_LOD_LEVELS, select_lod};
pub use material::{
    InstanceData3D, Material3D, MaterialDesc3D, MaterialId, MaterialUniform, MeshLayout3D,
    PassKind3D, VertexSemantic3D,
};
pub use mesh::{Mesh3D, MeshSlice3D, Vertex3D, cube, cube_unit};
pub use mesh_io::{
    MAX_MESH_INDICES, MAX_MESH_VERTICES, MESH_MAGIC, MESH_VERSION, MeshData, encode_mesh_bytes,
    load_mesh_bytes, parse_mesh_bytes,
};
pub use morph::{MAX_MORPH_TARGETS, MorphState3D, MorphTarget3D, apply_morph_weights};
pub use mp_core::{SlideResult3, move_and_slide_3d};
pub use mpm2::{
    BakedAsset3D, BakedLod3D, FLAG_HAS_ANIMATIONS, FLAG_HAS_LODS, FLAG_HAS_MORPHS, FLAG_HAS_SKIN,
    FLAG_MESHOPT_COMPRESSED, MPM2_MAGIC, MPM2_VERSION, parse_baked_asset_bytes,
};
pub use pipeline::{DEPTH_CLEAR_VALUE, DEPTH_COMPARE, DEPTH_FORMAT, Pipeline3D};
pub use renderer::{DepthOps3D, Renderer3D};
pub use shader::DEFAULT_3D_SHADER;
pub use skinning::{
    Joint3D, MAX_SKIN_JOINTS, Skeleton3D, SkeletonPose3D, SkinUniform, SkinUniformRing,
    SkinVertex3D, eval_skin_matrices,
};
pub use spring_arm::SpringArm3D;
pub use textured::{DEFAULT_3D_TEXTURED_SHADER, Pipeline3DConfig, Texture3D};
pub use uniforms::{DirectionalLight, ObjectUniform, SceneUniform, normal_matrix_from_model};
pub use wgsl_preprocess::{
    MAX_INCLUDE_DEPTH, PreprocessError, PreprocessedWgsl, SourceLocation, SourceSpan,
    WgslPreprocessor, WgslSourceMap,
};
