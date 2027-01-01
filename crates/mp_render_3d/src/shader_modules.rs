//! Modular built-in WGSL shader entry points assembled via [`WgslPreprocessor`].
//! All shaders are GLES3/WebGL2/WebGPU safe: uniform buffers only, no storage
//! buffers, compute, or derivatives; texture samples stay in uniform control flow.

pub use crate::shader_lighting::{CORE_COMMON_WGSL, CORE_LIGHTING_WGSL, CORE_SHADOWS_WGSL};
use crate::wgsl_preprocess::{PreprocessError, PreprocessedWgsl, WgslPreprocessor};

/// Lit single WGSL constant.
pub const LIT_SINGLE_WGSL: &str = r#"
#include "core/common.wgsl"
@group(0) @binding(0) var<uniform> scene: SceneUniform;
@group(0) @binding(1) var<uniform> lighting: LightingUniform;
@group(0) @binding(2) var shadow_map: texture_depth_2d;
@group(0) @binding(3) var shadow_sampler: sampler_comparison;
@group(1) @binding(0) var<uniform> object: ObjectUniform;
@group(2) @binding(0) var<uniform> material: MaterialUniform;
@group(2) @binding(1) var base_tex: texture_2d<f32>;
@group(2) @binding(2) var base_sampler: sampler;
#include "core/shadows.wgsl"
#include "core/lighting.wgsl"
struct VsIn {
    @location(0) position: vec3<f32>, @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>, @location(3) color: vec4<f32>,
};
struct VsOut {
    @builtin(position) clip: vec4<f32>, @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>, @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
};
@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    let world = object.model * vec4<f32>(in.position, 1.0);
    out.clip = scene.view_proj * world;
    out.world_pos = world.xyz;
    let n = in.normal;
    out.world_normal = n.x * object.normal_col0.xyz + n.y * object.normal_col1.xyz + n.z * object.normal_col2.xyz;
    out.uv = in.uv;
    out.color = in.color * object.base_color;
    return out;
}
@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let texel = textureSample(base_tex, base_sampler, in.uv);
    let tint = material.base_color * in.color * texel;
    let n = safe_normalize(in.world_normal);
    let v_vec = scene.camera_pos.xyz - in.world_pos;
    let raw_shadow = sample_shadow_factor(in.world_pos, n, length(v_vec));
    let shadow = select(1.0, raw_shadow, material.params.w > 0.5);
    if (material.params.z > 0.0 && tint.a < material.params.z) { discard; }
    let lit = eval_lighting(in.world_pos, n, safe_normalize(v_vec), tint.rgb, material.params.x, material.params.y, shadow);
    return finalize_3d_output(vec4<f32>(lit, tint.a), scene.light_dir.w);
}
"#;

/// Lit instanced WGSL constant.
pub const LIT_INSTANCED_WGSL: &str = r#"
#include "core/common.wgsl"
@group(0) @binding(0) var<uniform> scene: SceneUniform;
@group(0) @binding(1) var<uniform> lighting: LightingUniform;
@group(0) @binding(2) var shadow_map: texture_depth_2d;
@group(0) @binding(3) var shadow_sampler: sampler_comparison;
@group(2) @binding(0) var<uniform> material: MaterialUniform;
@group(2) @binding(1) var base_tex: texture_2d<f32>;
@group(2) @binding(2) var base_sampler: sampler;
#include "core/shadows.wgsl"
#include "core/lighting.wgsl"
struct VsIn {
    @location(0) position: vec3<f32>, @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>, @location(3) color: vec4<f32>,
    @location(4) model_c0: vec4<f32>, @location(5) model_c1: vec4<f32>,
    @location(6) model_c2: vec4<f32>, @location(7) model_c3: vec4<f32>,
    @location(8) inst_color: vec4<f32>,
};
struct VsOut {
    @builtin(position) clip: vec4<f32>, @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>, @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
};
@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    let model = mat4x4<f32>(in.model_c0, in.model_c1, in.model_c2, in.model_c3);
    let world = model * vec4<f32>(in.position, 1.0);
    out.clip = scene.view_proj * world;
    out.world_pos = world.xyz;
    out.world_normal = cofactor_normal(in.model_c0.xyz, in.model_c1.xyz, in.model_c2.xyz, in.normal);
    out.uv = in.uv;
    out.color = in.color * in.inst_color;
    return out;
}
@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let texel = textureSample(base_tex, base_sampler, in.uv);
    let tint = material.base_color * in.color * texel;
    let n = safe_normalize(in.world_normal);
    let v_vec = scene.camera_pos.xyz - in.world_pos;
    let raw_shadow = sample_shadow_factor(in.world_pos, n, length(v_vec));
    let shadow = select(1.0, raw_shadow, material.params.w > 0.5);
    if (material.params.z > 0.0 && tint.a < material.params.z) { discard; }
    let lit = eval_lighting(in.world_pos, n, safe_normalize(v_vec), tint.rgb, material.params.x, material.params.y, shadow);
    return finalize_3d_output(vec4<f32>(lit, tint.a), scene.light_dir.w);
}
"#;

/// Shadow depth single WGSL constant.
pub const SHADOW_DEPTH_SINGLE_WGSL: &str = r#"
#include "core/common.wgsl"
@group(0) @binding(0) var<uniform> scene: SceneUniform;
@group(1) @binding(0) var<uniform> object: ObjectUniform;
@vertex
fn vs_main(@location(0) position: vec3<f32>) -> @builtin(position) vec4<f32> {
    return scene.view_proj * (object.model * vec4<f32>(position, 1.0));
}
"#;

/// Shadow depth instanced WGSL constant.
pub const SHADOW_DEPTH_INSTANCED_WGSL: &str = r#"
#include "core/common.wgsl"
@group(0) @binding(0) var<uniform> scene: SceneUniform;
struct VsIn {
    @location(0) position: vec3<f32>,
    @location(4) model_c0: vec4<f32>, @location(5) model_c1: vec4<f32>,
    @location(6) model_c2: vec4<f32>, @location(7) model_c3: vec4<f32>,
};
@vertex
fn vs_main(in: VsIn) -> @builtin(position) vec4<f32> {
    let model = mat4x4<f32>(in.model_c0, in.model_c1, in.model_c2, in.model_c3);
    return scene.view_proj * (model * vec4<f32>(in.position, 1.0));
}
"#;

/// Lit skinned WGSL constant.
pub const LIT_SKINNED_WGSL: &str = r#"
#include "core/common.wgsl"
struct SkinUniform {
    joints: array<mat4x4<f32>, 64>,
};
@group(0) @binding(0) var<uniform> scene: SceneUniform;
@group(0) @binding(1) var<uniform> lighting: LightingUniform;
@group(0) @binding(2) var shadow_map: texture_depth_2d;
@group(0) @binding(3) var shadow_sampler: sampler_comparison;
@group(1) @binding(0) var<uniform> object: ObjectUniform;
@group(2) @binding(0) var<uniform> material: MaterialUniform;
@group(2) @binding(1) var base_tex: texture_2d<f32>;
@group(2) @binding(2) var base_sampler: sampler;
@group(3) @binding(0) var<uniform> skin: SkinUniform;
#include "core/shadows.wgsl"
#include "core/lighting.wgsl"
struct VsIn {
    @location(0) position: vec3<f32>, @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>, @location(3) color: vec4<f32>,
    @location(4) joints: vec4<u32>, @location(5) weights: vec4<f32>,
};
struct VsOut {
    @builtin(position) clip: vec4<f32>, @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>, @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
};
@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    let skin_mat = skin.joints[in.joints.x] * in.weights.x
        + skin.joints[in.joints.y] * in.weights.y
        + skin.joints[in.joints.z] * in.weights.z
        + skin.joints[in.joints.w] * in.weights.w;
    let local_pos = skin_mat * vec4<f32>(in.position, 1.0);
    let world = object.model * local_pos;
    out.clip = scene.view_proj * world;
    out.world_pos = world.xyz;
    let n = (skin_mat * vec4<f32>(in.normal, 0.0)).xyz;
    out.world_normal = n.x * object.normal_col0.xyz + n.y * object.normal_col1.xyz + n.z * object.normal_col2.xyz;
    out.uv = in.uv;
    out.color = in.color * object.base_color;
    return out;
}
@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let texel = textureSample(base_tex, base_sampler, in.uv);
    let tint = material.base_color * in.color * texel;
    let n = safe_normalize(in.world_normal);
    let v_vec = scene.camera_pos.xyz - in.world_pos;
    let raw_shadow = sample_shadow_factor(in.world_pos, n, length(v_vec));
    let shadow = select(1.0, raw_shadow, material.params.w > 0.5);
    if (material.params.z > 0.0 && tint.a < material.params.z) { discard; }
    let lit = eval_lighting(in.world_pos, n, safe_normalize(v_vec), tint.rgb, material.params.x, material.params.y, shadow);
    return finalize_3d_output(vec4<f32>(lit, tint.a), scene.light_dir.w);
}
"#;

/// Create a [`WgslPreprocessor`] pre-populated with all built-in 3D modules.
pub fn builtin_preprocessor() -> WgslPreprocessor {
    let mut pp = WgslPreprocessor::new();
    pp.register("core/common.wgsl", CORE_COMMON_WGSL);
    pp.register("core/shadows.wgsl", CORE_SHADOWS_WGSL);
    pp.register("core/lighting.wgsl", CORE_LIGHTING_WGSL);
    pp
}

/// Assemble a built-in modular 3D shader with its source map.
pub fn assemble_builtin_shader(
    name: &str,
    root_source: &str,
) -> Result<PreprocessedWgsl, PreprocessError> {
    builtin_preprocessor().preprocess(name, root_source)
}
