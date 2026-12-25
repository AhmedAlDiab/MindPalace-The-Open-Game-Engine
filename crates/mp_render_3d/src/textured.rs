//! Textured and alpha-blended configuration for [`crate::Pipeline3D`].

/// Configuration knobs for creating a [`crate::Pipeline3D`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pipeline3DConfig {
    /// Enable standard source-alpha blending for translucent meshes.
    pub alpha_blend: bool,
    /// Sample count. Only `1` is currently supported; non-1/MSAA requests
    /// are rejected because a multisampled color resolve path is not implemented.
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
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub sampler: wgpu::Sampler,
    pub width: u32,
    pub height: u32,
}

impl Texture3D {
    /// Upload tightly packed RGBA8 pixels into a GPU texture with repeat sampling.
    pub fn from_rgba(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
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
        let limit = device.limits().max_texture_dimension_2d;
        if width.max(height) > limit {
            return Err(format!(
                "texture dimensions {width}x{height} exceed limit {limit}"
            ));
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("mp-3d-texture"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("mp-3d-sampler"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Nearest,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });
        Ok(Self {
            texture,
            view,
            sampler,
            width,
            height,
        })
    }

    /// Fallback 1×1 opaque white texture.
    pub fn white_1x1(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        Self::from_rgba(device, queue, 1, 1, &[255, 255, 255, 255])
            .expect("1x1 white texture must always succeed")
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
    return vec4<f32>(lit, tint.a);
}
"#;
