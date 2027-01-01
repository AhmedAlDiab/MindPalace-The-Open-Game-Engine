//! Textured and alpha-blended configuration for [`crate::Pipeline3D`].

use mp_render::{
    AddressMode, FilterMode, GpuBackend, SamplerDesc, SamplerId, TextureDesc, TextureFormat,
    TextureId, TextureUsage,
};

/// Configuration knobs for creating a [`crate::Pipeline3D`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pipeline3DConfig {
    /// Enable standard source-alpha blending for translucent meshes.
    pub alpha_blend: bool,
    /// Sample count. Supports `1` (no MSAA) and `4` (4× MSAA resolved to the
    /// destination target); all other values are rejected.
    pub sample_count: u32,
    /// Bind a base-color texture + sampler at `@group(2)`.
    pub textured: bool,
}

impl Default for Pipeline3DConfig {
    fn default() -> Self {
        Self {
            alpha_blend: false,
            sample_count: 1,
            textured: false,
        }
    }
}

/// GLES3-safe RGBA8 3D texture plus linear-filtering sampler (`@group(2)`).
pub struct Texture3D {
    /// Identifier.
    pub id: TextureId,
    /// Sampler.
    pub sampler: SamplerId,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
}

impl Texture3D {
    /// Upload tightly packed RGBA8 pixels into a GPU texture with repeat sampling.
    pub fn from_rgba(
        backend: &mut dyn GpuBackend,
        width: u32,
        height: u32,
        rgba: &[u8],
    ) -> Result<Self, String> {
        if width == 0 || height == 0 {
            return Err("texture dimensions must be non-zero".to_owned());
        }
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| "texture byte size overflow".to_owned())?;
        if rgba.len() != expected {
            return Err(format!(
                "texture buffer length {} does not match {expected}",
                rgba.len()
            ));
        }
        let limit = backend.limits().max_texture_dimension_2d;
        if width.max(height) > limit {
            return Err(format!(
                "texture dimensions {width}x{height} exceed limit {limit}"
            ));
        }
        let id = backend
            .create_texture(&TextureDesc {
                label: "mp-3d-texture",
                width,
                height,
                format: TextureFormat::Rgba8UnormSrgb,
                usage: TextureUsage::TEXTURE_BINDING | TextureUsage::COPY_DST,
                sample_count: 1,
            })
            .map_err(|e| e.to_string())?;
        if let Err(error) = backend.write_texture(id, width, height, rgba) {
            backend.destroy_texture(id);
            return Err(error.to_string());
        }
        let sampler = backend
            .create_sampler(&SamplerDesc {
                label: "mp-3d-sampler",
                address_u: AddressMode::Repeat,
                address_v: AddressMode::Repeat,
                mag_filter: FilterMode::Nearest,
                min_filter: FilterMode::Linear,
                compare: None,
            })
            .map_err(|e| {
                backend.destroy_texture(id);
                e.to_string()
            })?;
        Ok(Self {
            id,
            sampler,
            width,
            height,
        })
    }

    /// Fallback 1×1 opaque white texture.
    pub fn white_1x1(backend: &mut dyn GpuBackend) -> Self {
        Self::from_rgba(backend, 1, 1, &[255, 255, 255, 255])
            .expect("1x1 white texture must always succeed")
    }

    /// Destroy.
    pub fn destroy(self, backend: &mut dyn GpuBackend) {
        backend.destroy_sampler(self.sampler);
        backend.destroy_texture(self.id);
    }
}

/// Blinn-Phong lit mesh shader sampling a base-color texture at `@group(2)`.
pub const DEFAULT_3D_TEXTURED_SHADER: &str = r#"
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

@group(0) @binding(0) var<uniform> scene: SceneUniform;
@group(1) @binding(0) var<uniform> object: ObjectUniform;
@group(2) @binding(0) var base_tex: texture_2d<f32>;
@group(2) @binding(1) var base_sampler: sampler;

struct VsIn {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) world_normal: vec3<f32>,
    @location(2) uv: vec2<f32>,
    @location(3) color: vec4<f32>,
};

@vertex
fn vs_main(in: VsIn) -> VsOut {
    var out: VsOut;
    let world = object.model * vec4<f32>(in.position, 1.0);
    out.clip = scene.view_proj * world;
    out.world_pos = world.xyz;
    let n = in.normal;
    out.world_normal = n.x * object.normal_col0.xyz
        + n.y * object.normal_col1.xyz
        + n.z * object.normal_col2.xyz;
    out.uv = in.uv;
    out.color = in.color;
    return out;
}

fn safe_normalize(v: vec3<f32>) -> vec3<f32> {
    let len_sq = dot(v, v);
    if len_sq > 1e-12 {
        return v * inverseSqrt(len_sq);
    }
    return vec3<f32>(0.0, 1.0, 0.0);
}

fn linear_to_srgb_channel(c: f32) -> f32 {
    let x = clamp(c, 0.0, 1.0);
    if (x <= 0.0031308) {
        return 12.92 * x;
    }
    return 1.055 * pow(x, 1.0 / 2.4) - 0.055;
}

fn finalize_output(color: vec4<f32>, encode_srgb: f32) -> vec4<f32> {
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

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let texel = textureSample(base_tex, base_sampler, in.uv);
    let tint = object.base_color * in.color * texel;
    let n = safe_normalize(in.world_normal);
    let l = safe_normalize(-scene.light_dir.xyz);
    let v = safe_normalize(scene.camera_pos.xyz - in.world_pos);
    let h = safe_normalize(l + v);
    let diffuse = max(dot(n, l), 0.0);
    var spec = 0.0;
    if (diffuse > 0.0) {
        spec = pow(max(dot(n, h), 0.0), object.params.x) * object.params.y;
    }
    let base = tint.rgb;
    let lit = base * scene.ambient.rgb
        + base * scene.light_color.rgb * diffuse
        + scene.light_color.rgb * spec;
    return finalize_output(vec4<f32>(lit, tint.a), scene.light_dir.w);
}
"#;
