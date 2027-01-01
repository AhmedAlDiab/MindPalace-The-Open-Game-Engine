//! Modular built-in WGSL lighting and shadow include sources.

/// Core common WGSL constant.
pub const CORE_COMMON_WGSL: &str = r#"
struct SceneUniform {
    view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    light_dir: vec4<f32>,
    light_color: vec4<f32>,
    ambient: vec4<f32>,
};
struct ObjectUniform {
    model: mat4x4<f32>,
    normal_col0: vec4<f32>,
    normal_col1: vec4<f32>,
    normal_col2: vec4<f32>,
    base_color: vec4<f32>,
    params: vec4<f32>,
};
struct MaterialUniform {
    base_color: vec4<f32>,
    params: vec4<f32>,
};
struct GpuLight3D {
    pos_range: vec4<f32>,
    dir_type: vec4<f32>,
    color_intensity: vec4<f32>,
    cone: vec4<f32>,
};
struct LightingUniform {
    cascade_vp: array<mat4x4<f32>, 3>,
    cascade_splits: vec4<f32>,
    shadow_params: vec4<f32>,
    counts: vec4<u32>,
    lights: array<GpuLight3D, 16>,
};
fn safe_normalize(v: vec3<f32>) -> vec3<f32> {
    let len_sq = dot(v, v);
    if (len_sq > 1e-12) { return v * inverseSqrt(len_sq); }
    return vec3<f32>(0.0, 1.0, 0.0);
}
fn cofactor_normal(c0: vec3<f32>, c1: vec3<f32>, c2: vec3<f32>, n: vec3<f32>) -> vec3<f32> {
    let n0 = cross(c1, c2);
    let n1 = cross(c2, c0);
    let n2 = cross(c0, c1);
    let det = dot(c0, n0);
    let raw = n.x * n0 + n.y * n1 + n.z * n2;
    if (abs(det) > 1e-8) { return raw * (1.0 / det); }
    return raw;
}
fn linear_to_srgb_channel(c: f32) -> f32 {
    let x = clamp(c, 0.0, 1.0);
    if (x <= 0.0031308) { return 12.92 * x; }
    return 1.055 * pow(x, 1.0 / 2.4) - 0.055;
}
fn finalize_3d_output(color: vec4<f32>, encode_srgb: f32) -> vec4<f32> {
    if (encode_srgb > 0.5) {
        return vec4<f32>(
            linear_to_srgb_channel(color.r),
            linear_to_srgb_channel(color.g),
            linear_to_srgb_channel(color.b),
            color.a,
        );
    }
    return color;
}
"#;

/// Core shadows WGSL constant.
pub const CORE_SHADOWS_WGSL: &str = r#"
fn sample_shadow_factor(world_pos: vec3<f32>, world_normal: vec3<f32>, view_dist: f32) -> f32 {
    let enabled = lighting.counts.y != 0u;
    let count = lighting.cascade_splits.w;
    var c_idx = 0u;
    if (view_dist > lighting.cascade_splits.x && count > 1.5) { c_idx = 1u; }
    if (view_dist > lighting.cascade_splits.y && count > 2.5) { c_idx = 2u; }
    let atlas_dim = max(lighting.shadow_params.w, 2.0);
    let biased_pos = world_pos + world_normal * lighting.shadow_params.x;
    let lp = lighting.cascade_vp[c_idx] * vec4<f32>(biased_pos, 1.0);
    let ndc = lp.xyz / max(lp.w, 1e-5);
    let local_uv = vec2<f32>(ndc.x * 0.5 + 0.5, -ndc.y * 0.5 + 0.5);
    let tile_col = f32(c_idx & 1u);
    let tile_row = f32((c_idx >> 1u) & 1u);
    let half_texel = 0.5 / atlas_dim;
    let clamped_uv = clamp(local_uv, vec2<f32>(half_texel * 2.0), vec2<f32>(1.0 - half_texel * 2.0));
    let atlas_uv = (vec2<f32>(tile_col, tile_row) + clamped_uv) * 0.5;
    let ref_depth = clamp(ndc.z - lighting.shadow_params.y, 0.0, 1.0);
    // Unconditional sample in uniform control flow (WebGPU/Tint + WebGL2/GLES3 valid).
    let cmp = textureSampleCompare(shadow_map, shadow_sampler, atlas_uv, ref_depth);
    let in_bounds = enabled
        && view_dist <= lighting.cascade_splits.z
        && local_uv.x >= 0.0 && local_uv.x <= 1.0
        && local_uv.y >= 0.0 && local_uv.y <= 1.0
        && ndc.z >= 0.0 && ndc.z <= 1.0;
    if (!in_bounds) { return 1.0; }
    return mix(1.0, cmp, lighting.shadow_params.z);
}
"#;

/// Core lighting WGSL constant.
pub const CORE_LIGHTING_WGSL: &str = r#"
fn eval_lighting(
    world_pos: vec3<f32>, n: vec3<f32>, v: vec3<f32>, base: vec3<f32>,
    spec_exp: f32, spec_str: f32, shadow: f32,
) -> vec3<f32> {
    let l_dir = safe_normalize(-scene.light_dir.xyz);
    let h_dir = safe_normalize(l_dir + v);
    let diff_dir = max(dot(n, l_dir), 0.0);
    var spec_dir = 0.0;
    if (diff_dir > 0.0) { spec_dir = pow(max(dot(n, h_dir), 0.0), spec_exp) * spec_str; }
    var lit = base * scene.ambient.rgb
        + (base * scene.light_color.rgb * diff_dir + scene.light_color.rgb * spec_dir) * shadow;
    let count = min(lighting.counts.x, 16u);
    for (var i = 0u; i < count; i = i + 1u) {
        let gl = lighting.lights[i];
        let to_light = gl.pos_range.xyz - world_pos;
        let dist_sq = dot(to_light, to_light);
        let range = max(gl.pos_range.w, 1e-4);
        if (dist_sq >= range * range) { continue; }
        let dist = sqrt(max(dist_sq, 1e-6));
        let l = to_light / dist;
        let att_ratio = clamp(1.0 - dist / range, 0.0, 1.0);
        var att = att_ratio * att_ratio * gl.color_intensity.w;
        if (gl.dir_type.w > 0.5) {
            let spot_cos = dot(-l, safe_normalize(gl.dir_type.xyz));
            let cone_eps = max(gl.cone.x - gl.cone.y, 1e-4);
            let cone_factor = clamp((spot_cos - gl.cone.y) / cone_eps, 0.0, 1.0);
            att = att * cone_factor * cone_factor;
        }
        let diff = max(dot(n, l), 0.0);
        var spec = 0.0;
        if (diff > 0.0) {
            let h = safe_normalize(l + v);
            spec = pow(max(dot(n, h), 0.0), spec_exp) * spec_str;
        }
        lit = lit + (base * gl.color_intensity.rgb * diff + gl.color_intensity.rgb * spec) * att;
    }
    return lit;
}
"#;
