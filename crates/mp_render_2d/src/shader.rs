//! One GLES3-safe WGSL module for all four quad modes.
//!
//! The vertex shader expands six vertices per instance with
//! `@builtin(vertex_index)` and transforms them through the instance's model
//! matrix. The fragment shader switches on the flat `flags.x` mode:
//!
//! * `0` sprite — sample the atlas and multiply by the tint;
//! * `1` SDF — evaluate a rounded box with anti-aliasing;
//! * `2` 9-slice — map the local quad to the source frame with fixed corners;
//! * `3` MSDF — take the median of RGB and smoothstep the distance.
//!
//! There are no storage buffers, no texture arrays and no derivative features
//! beyond `fwidth`, so the module runs on GLES3/WebGL2-class devices.

/// The default shader used by [`crate::Renderer2D`].
pub const DEFAULT_QUAD_SHADER: &str = r#"
struct Viewport {
    size: vec4<f32>,
    camera: vec4<f32>,
    params: vec4<f32>,
};

@group(0) @binding(0) var<uniform> viewport: Viewport;
@group(0) @binding(1) var atlas_texture: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;

struct InstanceIn {
    @location(0) model_0: vec4<f32>,
    @location(1) model_1: vec4<f32>,
    @location(2) model_2: vec4<f32>,
    @location(3) model_3: vec4<f32>,
    @location(4) uv_min_max: vec4<f32>,
    @location(5) color_rgba: vec4<f32>,
    @location(6) corner_radii: vec4<f32>,
    @location(7) border_color: vec4<f32>,
    @location(8) params: vec4<f32>,
    @location(9) flags: vec4<u32>,
    @location(10) clip_rect: vec4<f32>,
};

struct VsOut {
    @builtin(position) position: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) uv_rect: vec4<f32>,
    @location(2) color_rgba: vec4<f32>,
    @location(3) corner_radii: vec4<f32>,
    @location(4) border_color: vec4<f32>,
    @location(5) params: vec4<f32>,
    @location(6) half_size: vec2<f32>,
    @location(7) @interpolate(flat) flags: vec4<u32>,
    @location(8) screen_pos: vec2<f32>,
    @location(9) @interpolate(flat) clip_rect: vec4<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32, instance: InstanceIn) -> VsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 1.0, -1.0),
        vec2<f32>(-1.0,  1.0),
        vec2<f32>(-1.0,  1.0),
        vec2<f32>( 1.0, -1.0),
        vec2<f32>( 1.0,  1.0),
    );
    let corner = corners[vertex_index];
    let model = mat4x4<f32>(
        instance.model_0,
        instance.model_1,
        instance.model_2,
        instance.model_3,
    );
    let world = model * vec4<f32>(corner, 0.0, 1.0);
    let half_screen = max(viewport.size.xy, vec2<f32>(1.0)) * 0.5;
    let delta = world.xy - viewport.camera.xy;
    var centered = vec2<f32>(
        viewport.params.x * delta.x + viewport.params.y * delta.y,
        -viewport.params.y * delta.x + viewport.params.x * delta.y) * viewport.camera.z;
    if ((instance.flags.w & 1u) != 0u) { centered = world.xy - half_screen; }
    let ndc = centered / half_screen;

    var out: VsOut;
    out.position = vec4<f32>(ndc.x, -ndc.y, 0.0, 1.0);
    out.local = corner;
    out.uv_rect = instance.uv_min_max;
    out.color_rgba = instance.color_rgba;
    out.corner_radii = instance.corner_radii;
    out.border_color = instance.border_color;
    out.params = instance.params;
    // The model matrix's first two columns are the half extents rotated into
    // world space. Their lengths recover the unscaled half size.
    out.half_size = vec2<f32>(
        length(model[0].xyz),
        length(model[1].xyz),
    );
    out.flags = instance.flags;
    out.screen_pos = centered + half_screen;
    out.clip_rect = instance.clip_rect;
    return out;
}

fn median3(r: f32, g: f32, b: f32) -> f32 {
    return max(min(r, g), min(max(r, g), b));
}

fn sample_atlas(uv: vec2<f32>) -> vec4<f32> {
    return textureSample(atlas_texture, atlas_sampler, uv);
}

fn sd_round_box(p: vec2<f32>, half_size: vec2<f32>, radius: f32) -> f32 {
    let q = abs(p) - half_size + vec2<f32>(radius);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - radius;
}

/// Distance to the M7 SDF sub-shape (`kind` = flags.z): 0 rounded box,
/// 1 ring (annulus, `inner_r` px), 2 arc (round-capped sector, start/sweep).
fn sdf_shape_distance(p: vec2<f32>, half_size: vec2<f32>, radius: f32, kind: u32,
                      inner_r: f32, start_rad: f32, sweep_rad: f32) -> f32 {
    var d = sd_round_box(p, half_size, radius);
    if (kind == 1u || kind == 2u) {
        let outer_r = half_size.x;
        let inner = clamp(inner_r, 0.0, outer_r);
        let mid = (outer_r + inner) * 0.5;
        let half_t = (outer_r - inner) * 0.5;
        let r = length(p);
        d = abs(r - mid) - half_t;
        if (kind == 2u) {
            let sweep = clamp(sweep_rad, 0.0, 6.2831853);
            var rel = atan2(p.y, p.x) - start_rad;
            rel = rel - 6.2831853 * floor(rel / 6.2831853);
            if (rel > sweep) {
                let start_pt = vec2<f32>(cos(start_rad), sin(start_rad)) * mid;
                let end_pt = vec2<f32>(cos(start_rad + sweep), sin(start_rad + sweep)) * mid;
                let d_cap = min(length(p - start_pt), length(p - end_pt)) - half_t;
                d = max(d, d_cap);
            }
        }
    } else if (kind == 4u) {
        let ab = max(half_size, vec2<f32>(0.0001));
        let k0 = length(p / ab);
        let k1 = length(p / (ab * ab));
        if (k1 > 0.00001) {
            d = k0 * (k0 - 1.0) / k1;
        } else {
            d = -min(ab.x, ab.y);
        }
    } else if (kind == 5u) {
        // Inigo Quilez exact regular hexagon SDF (flat-top / pointy-top symmetric via abs).
        let k = vec3<f32>(-0.866025404, 0.5, 0.577350269);
        let corner_r = clamp(radius, 0.0, min(half_size.x, half_size.y) * 0.5);
        let r = max(min(half_size.x, half_size.y) - corner_r, 0.0001);
        var q = abs(p);
        q = q - 2.0 * min(dot(k.xy, q), 0.0) * k.xy;
        q = q - vec2<f32>(clamp(q.x, -k.z * r, k.z * r), r);
        d = length(q) * sign(q.y) - corner_r;
    }
    return d;
}

fn nine_slice_uv(input: VsOut) -> vec2<f32> {
    let half_size = max(input.half_size, vec2<f32>(0.0001));
    let border = vec4<f32>(
        min(input.params.x, half_size.x),
        min(input.params.y, half_size.y),
        min(input.params.z, half_size.x),
        min(input.params.w, half_size.y),
    );
    let inset = clamp(input.corner_radii, vec4<f32>(0.0), vec4<f32>(1.0));
    let uv_span = input.uv_rect.zw - input.uv_rect.xy;
    let p = input.local * half_size;

    let left_edge = -half_size.x + border.x;
    let right_edge = half_size.x - border.z;
    var u = 0.0;
    if (border.x > 0.0 && p.x <= left_edge) {
        let t = (p.x + half_size.x) / border.x;
        u = input.uv_rect.x + t * inset.x * uv_span.x;
    } else if (border.z > 0.0 && p.x >= right_edge) {
        let t = (half_size.x - p.x) / border.z;
        u = input.uv_rect.z - t * inset.z * uv_span.x;
    } else {
        let span = max(right_edge - left_edge, 0.0001);
        let t = clamp((p.x - left_edge) / span, 0.0, 1.0);
        let u0 = input.uv_rect.x + inset.x * uv_span.x;
        let u1 = input.uv_rect.z - inset.z * uv_span.x;
        u = mix(u0, u1, t);
    }

    let top_edge = -half_size.y + border.y;
    let bottom_edge = half_size.y - border.w;
    var v = 0.0;
    if (border.y > 0.0 && p.y <= top_edge) {
        let t = (p.y + half_size.y) / border.y;
        v = input.uv_rect.y + t * inset.y * uv_span.y;
    } else if (border.w > 0.0 && p.y >= bottom_edge) {
        let t = (half_size.y - p.y) / border.w;
        v = input.uv_rect.w - t * inset.w * uv_span.y;
    } else {
        let span = max(bottom_edge - top_edge, 0.0001);
        let t = clamp((p.y - top_edge) / span, 0.0, 1.0);
        let v0 = input.uv_rect.y + inset.y * uv_span.y;
        let v1 = input.uv_rect.w - inset.w * uv_span.y;
        v = mix(v0, v1, t);
    }

    return vec2<f32>(u, v);
}

fn linear_to_srgb_channel(c: f32) -> f32 {
    let x = clamp(c, 0.0, 1.0);
    if (x <= 0.0031308) {
        return 12.92 * x;
    }
    return 1.055 * pow(x, 1.0 / 2.4) - 0.055;
}

fn finalize_output(color: vec4<f32>) -> vec4<f32> {
    if (viewport.params.w > 0.5) {
        return vec4<f32>(
            linear_to_srgb_channel(color.r),
            linear_to_srgb_channel(color.g),
            linear_to_srgb_channel(color.b),
            color.a,
        );
    }
    return color;
}

@fragment
fn fs_main(input: VsOut) -> @location(0) vec4<f32> {
    // Hoist textureSample and fwidth calls into uniform control flow before
    // any non-uniform clip discard or mode branch (required by strict WGSL).
    let mode = input.flags.x;
    let linear_uv = mix(input.uv_rect.xy, input.uv_rect.zw, input.local * 0.5 + 0.5);
    let sample_uv = select(linear_uv, nine_slice_uv(input), mode == 2u);
    let sampled = sample_atlas(sample_uv);
    let msdf_sd = median3(sampled.r, sampled.g, sampled.b) - 0.5;
    let msdf_aa = max(fwidth(msdf_sd), 0.0001);

    // Mode 1: procedural SDF shape (unknown modes fall through to SDF).
    // flags.z selects box (0) / ring (1) / arc (2) / capsule (3). Shadow
    // strength rides in params.w (0.0 in legacy ctors); when strength > 0,
    // params.y is the shadow pad so offsets/feathers are not clipped at the
    // quad edge, while legacy quads (params.w == 0) stay pixel-identical (for
    // arcs params.y is the sweep; a capsule pre-pads its model matrix and uses
    // params.w as the glow strength instead).
    let half_size = max(input.uv_rect.xy, vec2<f32>(0.0001));
    let radius = clamp(input.corner_radii.x, 0.0, min(half_size.x, half_size.y));
    let shape_kind = input.flags.z;
    let feather = max(input.corner_radii.y, 0.0);
    let strength = clamp(input.params.w, 0.0, 1.0);
    var padded_half = half_size;
    if (strength > 0.0) {
        padded_half = half_size + vec2<f32>(max(input.params.y, 0.0));
    }
    let inner_r = input.uv_rect.z;
    let start_rad = input.uv_rect.w;
    let sweep_rad = input.params.y;
    var distance = 0.0;
    let p = input.local * padded_half;
    if (shape_kind == 3u) {
        // Capsule: the model matrix already carries the glow pad, so local
        // space is the padded box. uv_min_max.x is the outer half length
        // (segment + cap); corner_radii.x is the cap radius.
        let lp = input.local * input.half_size;
        let cap_r = max(input.corner_radii.x, 0.0001);
        let seg = max(input.uv_rect.x - cap_r, 0.0);
        let to_axis = lp - vec2<f32>(clamp(lp.x, -seg, seg), 0.0);
        distance = length(to_axis) - cap_r;
    } else {
        distance = sdf_shape_distance(p, half_size, radius, shape_kind, inner_r, start_rad, sweep_rad);
    }
    let sdf_aa = max(fwidth(distance), 0.0001);

    if ((input.flags.w & 2u) != 0u) {
        let lo = input.clip_rect.xy;
        let hi = lo + input.clip_rect.zw;
        if (input.screen_pos.x < lo.x || input.screen_pos.x >= hi.x || input.screen_pos.y < lo.y || input.screen_pos.y >= hi.y) {
            discard;
        }
    }

    if (mode == 0u) {
        if (input.border_color.a > 0.0) {
            let base = sampled * input.color_rgba;
            let flash_mix = clamp(input.border_color.a, 0.0, 1.0);
            return finalize_output(vec4<f32>(mix(base.rgb, input.border_color.rgb, flash_mix), base.a));
        }
        return finalize_output(sampled * input.color_rgba);
    }

    if (mode == 2u) {
        return finalize_output(sampled * input.color_rgba);
    }

    if (mode == 3u) {
        let alpha = smoothstep(-msdf_aa, msdf_aa, msdf_sd);
        return finalize_output(vec4<f32>(input.color_rgba.rgb, input.color_rgba.a * alpha));
    }

    let aa = sdf_aa;
    let outer = 1.0 - smoothstep(-aa, aa, distance);

    var colour = input.color_rgba;
    var alpha = outer * input.color_rgba.a;

    let border = max(input.params.x, 0.0);
    if (border > 0.0) {
        let inner = distance + border;
        let inner_alpha = 1.0 - smoothstep(-aa, aa, inner);
        colour = mix(input.border_color, input.color_rgba, inner_alpha);
        alpha = outer * mix(input.border_color.a, input.color_rgba.a, inner_alpha);
    }

    if (strength > 0.0) {
        if (shape_kind == 3u) {
            // Capsule glow: a halo that is strongest at the outline and fades
            // out over `feather` (corner_radii.y) to nothing at the padded
            // edge. `border_color` tints it and its alpha scales it.
            let halo = clamp(1.0 - distance / max(feather, 0.0001), 0.0, 1.0)
                * strength * input.border_color.a;
            let out_a = alpha + halo * (1.0 - alpha);
            if (out_a > 0.0001) {
                let mixed_rgb = (colour.rgb * alpha + input.border_color.rgb * halo * (1.0 - alpha)) / out_a;
                colour = vec4<f32>(mixed_rgb, out_a);
            }
            alpha = out_a;
        } else {
            // Soft drop shadow, same pass: shape distance at the offset point,
            // border-tinted falloff composited under the shape (feather 0 = hard).
            let sd = sdf_shape_distance(p - input.corner_radii.zw, half_size, radius, shape_kind, inner_r, start_rad, sweep_rad);
            let shadow_a = clamp(1.0 - smoothstep(-aa, max(feather, aa), sd), 0.0, 1.0) * strength * input.border_color.a;
            let out_a = alpha + shadow_a * (1.0 - alpha);
            if (out_a > 0.0001) {
                let mixed_rgb = (colour.rgb * alpha + input.border_color.rgb * shadow_a * (1.0 - alpha)) / out_a;
                colour = vec4<f32>(mixed_rgb, out_a);
            }
            alpha = out_a;
        }
    }

    return finalize_output(vec4<f32>(colour.rgb, alpha));
}
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quad::{QUAD_MODE_MSDF, QUAD_MODE_NINE_SLICE, QUAD_MODE_SDF, QUAD_MODE_SPRITE};

    #[test]
    fn shader_has_one_module_for_all_four_modes() {
        assert!(DEFAULT_QUAD_SHADER.contains("fn vs_main"));
        assert!(DEFAULT_QUAD_SHADER.contains("fn fs_main"));
        assert!(DEFAULT_QUAD_SHADER.contains("mode == 0u"));
        assert!(DEFAULT_QUAD_SHADER.contains("mode == 2u"));
        assert!(DEFAULT_QUAD_SHADER.contains("mode == 3u"));
        assert!(DEFAULT_QUAD_SHADER.contains("sd_round_box"));
        assert!(DEFAULT_QUAD_SHADER.contains("sdf_shape_distance"));
        assert!(DEFAULT_QUAD_SHADER.contains("shape_kind == 3u"));
        assert!(DEFAULT_QUAD_SHADER.contains("capsule"));
        assert!(DEFAULT_QUAD_SHADER.contains("params.w"));
        assert!(DEFAULT_QUAD_SHADER.contains("nine_slice_uv"));
        assert!(DEFAULT_QUAD_SHADER.contains("median3"));
        assert!(DEFAULT_QUAD_SHADER.contains("clip_rect"));
        assert!(DEFAULT_QUAD_SHADER.contains("discard"));
        assert!(DEFAULT_QUAD_SHADER.contains("flags.w & 2u"));
    }

    #[test]
    fn shader_is_gles3_safe() {
        for forbidden in [
            "var<storage",
            "texture_storage",
            "texture_2d_array",
            "sampler_comparison",
            "atomic",
        ] {
            assert!(
                !DEFAULT_QUAD_SHADER.contains(forbidden),
                "shader must not contain {forbidden}"
            );
        }
    }

    #[test]
    fn mode_constants_are_the_values_the_shader_switches_on() {
        assert_eq!(QUAD_MODE_SPRITE, 0);
        assert_eq!(QUAD_MODE_SDF, 1);
        assert_eq!(QUAD_MODE_NINE_SLICE, 2);
        assert_eq!(QUAD_MODE_MSDF, 3);
    }

    #[test]
    fn fs_main_keeps_texture_sample_and_fwidth_before_discard_and_mode_branches() {
        let fs = DEFAULT_QUAD_SHADER
            .split("fn fs_main")
            .nth(1)
            .expect("fs_main exists");
        let discard_pos = fs.find("discard;").expect("discard exists in fs_main");
        let mode_branch_pos = fs
            .find("if (mode == 0u)")
            .expect("mode branch exists in fs_main");
        let boundary = discard_pos.min(mode_branch_pos);
        for token in ["sample_atlas(", "textureSample(", "fwidth("] {
            for (pos, _) in fs.match_indices(token) {
                assert!(
                    pos < boundary,
                    "{token} must appear before discard/mode branches (pos {pos} >= {boundary})"
                );
            }
        }
    }
}
