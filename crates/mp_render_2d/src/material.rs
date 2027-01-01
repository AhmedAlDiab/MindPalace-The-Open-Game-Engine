//! GLES3-safe custom 2D fragment material contract and WGSL validation.

/// Maximum UTF-8 byte length accepted for a custom 2D fragment shader (256 KiB).
pub use mp_schema::MAX_MATERIAL_SHADER_BYTES;

/// Fixed 64-byte uniform block passed to custom `fs_material` shaders.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct MaterialUniform {
    /// Params.
    pub params: [[f32; 4]; 4],
}

const _: () = assert!(core::mem::size_of::<MaterialUniform>() == 64);

impl MaterialUniform {
    /// Construct from array.
    pub fn from_array(p: [f32; 16]) -> Self {
        Self {
            params: [
                [p[0], p[1], p[2], p[3]],
                [p[4], p[5], p[6], p[7]],
                [p[8], p[9], p[10], p[11]],
                [p[12], p[13], p[14], p[15]],
            ],
        }
    }
}

/// Fixed GLES3-safe wrapper header defining viewport/material uniforms,
/// `vs_main`, and `fs_main` around a user-supplied `fn fs_material`.
pub const MATERIAL_WGSL_HEADER: &str = r#"
struct Viewport {
    size: vec4<f32>,
    camera: vec4<f32>,
    params: vec4<f32>,
};

struct MaterialUniform {
    p0: vec4<f32>,
    p1: vec4<f32>,
    p2: vec4<f32>,
    p3: vec4<f32>,
};

struct MaterialQuad {
    center_size: vec4<f32>,
    color: vec4<f32>,
    rot: vec4<f32>,
};

struct MaterialInput {
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

struct MaterialVsOut {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
};

@group(0) @binding(0) var<uniform> viewport: Viewport;
@group(0) @binding(1) var<uniform> mat_uniform: MaterialUniform;
@group(0) @binding(2) var<uniform> mat_quad: MaterialQuad;

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> MaterialVsOut {
    var corners = array<vec2<f32>, 6>(
        vec2<f32>(-0.5, -0.5),
        vec2<f32>(0.5, -0.5),
        vec2<f32>(0.5, 0.5),
        vec2<f32>(-0.5, -0.5),
        vec2<f32>(0.5, 0.5),
        vec2<f32>(-0.5, 0.5),
    );
    let c = corners[idx];
    let local = c * mat_quad.center_size.zw;
    let cr = cos(mat_quad.rot.x);
    let sr = sin(mat_quad.rot.x);
    let world = mat_quad.center_size.xy + vec2<f32>(
        local.x * cr - local.y * sr,
        local.x * sr + local.y * cr,
    );
    let half_screen = max(viewport.size.xy, vec2<f32>(1.0)) * 0.5;
    let delta = world - viewport.camera.xy;
    let centered = vec2<f32>(
        viewport.params.x * delta.x + viewport.params.y * delta.y,
        -viewport.params.y * delta.x + viewport.params.x * delta.y,
    ) * viewport.camera.z;
    let ndc = centered / half_screen;
    var out: MaterialVsOut;
    out.position = vec4<f32>(ndc.x, -ndc.y, 0.0, 1.0);
    out.uv = c + vec2<f32>(0.5, 0.5);
    out.color = mat_quad.color;
    return out;
}
"#;

const MATERIAL_WGSL_FOOTER: &str = r#"
fn mp_linear_to_srgb_channel(c: f32) -> f32 {
    let x = clamp(c, 0.0, 1.0);
    if (x <= 0.0031308) {
        return 12.92 * x;
    }
    return 1.055 * pow(x, 1.0 / 2.4) - 0.055;
}

fn mp_finalize_material_output(color: vec4<f32>) -> vec4<f32> {
    if (viewport.params.w > 0.5) {
        return vec4<f32>(
            mp_linear_to_srgb_channel(color.r),
            mp_linear_to_srgb_channel(color.g),
            mp_linear_to_srgb_channel(color.b),
            color.a,
        );
    }
    return color;
}

@fragment
fn fs_main(v: MaterialVsOut) -> @location(0) vec4<f32> {
    var input: MaterialInput;
    input.uv = v.uv;
    input.color = v.color;
    return mp_finalize_material_output(fs_material(input, mat_uniform));
}
"#;

/// Wrap user-supplied `fn fs_material(in: MaterialInput, u: MaterialUniform) -> vec4<f32>`.
pub fn wrap_material_wgsl(user_src: &str) -> String {
    let mut out = String::with_capacity(
        MATERIAL_WGSL_HEADER.len() + user_src.len() + MATERIAL_WGSL_FOOTER.len() + 2,
    );
    out.push_str(MATERIAL_WGSL_HEADER);
    out.push('\n');
    out.push_str(user_src);
    out.push('\n');
    out.push_str(MATERIAL_WGSL_FOOTER);
    out
}

/// Static pre-check (no GPU required) matching `mp_tools::validate_scene_assets`.
pub fn check_material_source(user_src: &str) -> Result<(), String> {
    if user_src.trim().is_empty() {
        return Err("material shader is empty".to_owned());
    }
    if user_src.len() > MAX_MATERIAL_SHADER_BYTES {
        return Err(format!(
            "material shader exceeds {} bytes ({} bytes)",
            MAX_MATERIAL_SHADER_BYTES,
            user_src.len()
        ));
    }
    if !user_src.contains("fn fs_material") {
        return Err("material shader must define `fn fs_material`".to_owned());
    }
    Ok(())
}

/// Validate and wrap a custom 2D material shader on `backend`.
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub fn validate_material_wgsl(
    backend: &impl mp_render::AsyncGpuBackend,
    user_src: &str,
) -> Result<String, String> {
    pollster::block_on(validate_material_wgsl_async(backend, user_src))
}

/// Wrap a custom material and await its shader validation verdict.
pub async fn validate_material_wgsl_async(
    backend: &impl mp_render::AsyncGpuBackend,
    user_src: &str,
) -> Result<String, String> {
    check_material_source(user_src)?;
    let wrapped = wrap_material_wgsl(user_src);
    backend
        .validate_wgsl_async("mp-material-2d-validate", &wrapped)
        .await
        .map_err(|e| e.to_string())?;
    Ok(wrapped)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uniform_is_64_bytes_and_precheck_enforces_entry_point() {
        assert_eq!(core::mem::size_of::<MaterialUniform>(), 64);
        assert!(check_material_source("").is_err());
        assert!(check_material_source("fn other() -> f32 { return 1.0; }").is_err());
        let ok =
            "fn fs_material(in: MaterialInput, u: MaterialUniform) -> vec4<f32> { return u.p0; }";
        assert!(check_material_source(ok).is_ok());
        let wrapped = wrap_material_wgsl(ok);
        assert!(wrapped.contains("fn vs_main") && wrapped.contains("fn fs_main"));
    }
}
