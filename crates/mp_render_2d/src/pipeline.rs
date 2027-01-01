//! Render pipeline, camera and viewport maths for the 2D quad renderer.
//!
//! All GPU objects are owned as backend-agnostic handles inside `GpuBackend`.

use mp_render::{
    AddressMode, AsyncGpuBackend, BindGroupEntryDesc, BindGroupId, BindGroupLayoutEntryDesc,
    BindGroupLayoutId, BindingType, BufferId, ColorWriteMask, CullMode, FilterMode, GpuBackend,
    PipelineDesc, PipelineId, SamplerDesc, SamplerId, ShaderStage, TextureFormat, TextureId,
};

use crate::blend::BlendMode2D;
use crate::quad::QuadInstance;
use crate::shader::DEFAULT_QUAD_SHADER;

pub use crate::camera_view::CameraView;

/// Sub-rectangle of the render target, in physical pixels. Used by
/// `mp preview --phone-frame` to letterbox the 9:20 content area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewportRect {
    /// X component.
    pub x: f32,
    /// Y component.
    pub y: f32,
    /// Width.
    pub width: f32,
    /// Height.
    pub height: f32,
}

#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
/// Viewport uniform.
pub struct ViewportUniform {
    /// Size.
    pub size: [f32; 4],
    /// Camera.
    pub camera: [f32; 4],
    /// Params.
    pub params: [f32; 4],
}

impl ViewportUniform {
    /// Create a new instance.
    pub fn new(canvas: (u32, u32), camera: CameraView) -> Self {
        let (sin, cos) = mp_core::sin_cos_rad(camera.rotation_rad);
        Self {
            size: [canvas.0.max(1) as f32, canvas.1.max(1) as f32, 0.0, 0.0],
            camera: [camera.x, camera.y, camera.zoom.max(0.01_f32.next_up()), 0.0],
            params: [cos, sin, 0.0, 0.0],
        }
    }
}

/// A compiled quad pipeline set (`Alpha`, `Additive`, `Multiply`) with
/// caller-owned dynamic offset viewport uniform slots.
pub struct QuadPipeline {
    pipelines: [PipelineId; 3],
    /// Bind group layout.
    pub bind_group_layout: BindGroupLayoutId,
    /// Sampler.
    pub sampler: SamplerId,
}

impl QuadPipeline {
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    /// Create a new instance.
    pub fn new(
        backend: &mut impl AsyncGpuBackend,
        format: TextureFormat,
        shader_source: &str,
    ) -> Result<Self, String> {
        pollster::block_on(Self::new_async(backend, format, shader_source))
    }

    /// Synchronous creation for object-safe `&mut dyn GpuBackend` callers on native hosts.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn new_sync(
        backend: &mut dyn GpuBackend,
        format: TextureFormat,
        shader_source: &str,
    ) -> Result<Self, String> {
        let (bind_group_layout, sampler) = create_quad_layout_and_sampler(backend)?;
        let layouts = [bind_group_layout];
        let buffers = [QuadInstance::VERTEX_LAYOUT];
        let mut created = [None; 3];
        for (idx, blend) in BlendMode2D::ALL.into_iter().enumerate() {
            let desc = quad_pipeline_desc(shader_source, &layouts, &buffers, format, blend);
            match backend.create_pipeline(&desc) {
                Ok(id) => created[idx] = Some(id),
                Err(error) => {
                    for pipe in created.into_iter().flatten() {
                        backend.destroy_pipeline(pipe);
                    }
                    backend.destroy_sampler(sampler);
                    backend.destroy_bind_group_layout(bind_group_layout);
                    return Err(error.to_string());
                }
            }
        }
        Ok(Self {
            pipelines: [
                created[0].unwrap(),
                created[1].unwrap(),
                created[2].unwrap(),
            ],
            bind_group_layout,
            sampler,
        })
    }

    /// Compile the shader and validate the format-specific pipelines.
    pub async fn new_async(
        backend: &mut impl AsyncGpuBackend,
        format: TextureFormat,
        shader_source: &str,
    ) -> Result<Self, String> {
        let (bind_group_layout, sampler) = create_quad_layout_and_sampler(backend)?;
        let layouts = [bind_group_layout];
        let buffers = [QuadInstance::VERTEX_LAYOUT];
        let mut created = [None; 3];
        for (idx, blend) in BlendMode2D::ALL.into_iter().enumerate() {
            let desc = quad_pipeline_desc(shader_source, &layouts, &buffers, format, blend);
            match backend.create_pipeline_checked_async(&desc).await {
                Ok(id) => created[idx] = Some(id),
                Err(error) => {
                    for pipe in created.into_iter().flatten() {
                        backend.destroy_pipeline(pipe);
                    }
                    backend.destroy_sampler(sampler);
                    backend.destroy_bind_group_layout(bind_group_layout);
                    return Err(error.to_string());
                }
            }
        }
        Ok(Self {
            pipelines: [
                created[0].unwrap(),
                created[1].unwrap(),
                created[2].unwrap(),
            ],
            bind_group_layout,
            sampler,
        })
    }

    /// Create bind group.
    pub fn create_bind_group(
        &self,
        backend: &mut dyn GpuBackend,
        viewport_buffer: BufferId,
        texture: TextureId,
    ) -> Result<BindGroupId, String> {
        backend
            .create_bind_group(
                "mp-quad-bind-group",
                self.bind_group_layout,
                &[
                    BindGroupEntryDesc::Buffer {
                        binding: 0,
                        buffer: viewport_buffer,
                        offset: 0,
                        size: core::mem::size_of::<ViewportUniform>() as u64,
                    },
                    BindGroupEntryDesc::Texture {
                        binding: 1,
                        texture,
                    },
                    BindGroupEntryDesc::Sampler {
                        binding: 2,
                        sampler: self.sampler,
                    },
                ],
            )
            .map_err(|e| e.to_string())
    }

    /// Destroy.
    pub fn destroy(self, backend: &mut dyn GpuBackend) {
        for pipe in self.pipelines {
            backend.destroy_pipeline(pipe);
        }
        backend.destroy_sampler(self.sampler);
        backend.destroy_bind_group_layout(self.bind_group_layout);
    }

    /// Pipeline.
    pub fn pipeline(&self) -> PipelineId {
        self.pipelines[0]
    }

    /// Pipeline for.
    pub fn pipeline_for(&self, blend: BlendMode2D) -> PipelineId {
        self.pipelines[blend.index()]
    }
}

impl Default for ViewportUniform {
    fn default() -> Self {
        Self::new((1, 1), CameraView::default())
    }
}

/// The default shader source, re-exported for tooling and hot reload.
pub const DEFAULT_SHADER: &str = DEFAULT_QUAD_SHADER;

/// Fit a content rectangle with `content_aspect` (width / height) inside
/// `(width, height)` and centre it. The result never exceeds the target.
pub fn fit_viewport(width: u32, height: u32, content_aspect: f32) -> ViewportRect {
    if width == 0 || height == 0 {
        return ViewportRect {
            x: 0.0,
            y: 0.0,
            width: 0.0,
            height: 0.0,
        };
    }
    let width = width as f32;
    let height = height as f32;
    let aspect = if content_aspect.is_finite() && content_aspect > 0.0 {
        content_aspect
    } else {
        1.0
    };
    let window_aspect = width / height;
    if window_aspect > aspect {
        let content_width = height * aspect;
        ViewportRect {
            x: (width - content_width) * 0.5,
            y: 0.0,
            width: content_width,
            height,
        }
    } else {
        let content_height = width / aspect;
        ViewportRect {
            x: 0.0,
            y: (height - content_height) * 0.5,
            width,
            height: content_height,
        }
    }
}

/// Scales a 9:20 content rectangle into `(width, height)` and centres it.
pub fn phone_viewport(width: u32, height: u32) -> ViewportRect {
    fit_viewport(width, height, 9.0 / 20.0)
}

fn create_quad_layout_and_sampler(
    backend: &mut dyn GpuBackend,
) -> Result<(BindGroupLayoutId, SamplerId), String> {
    let bgl_entries = [
        BindGroupLayoutEntryDesc {
            binding: 0,
            visibility: ShaderStage::VERTEX_FRAGMENT,
            ty: BindingType::UniformBuffer {
                has_dynamic_offset: true,
                min_binding_size: core::mem::size_of::<ViewportUniform>() as u64,
            },
        },
        BindGroupLayoutEntryDesc {
            binding: 1,
            visibility: ShaderStage::FRAGMENT,
            ty: BindingType::Texture2D { filterable: true },
        },
        BindGroupLayoutEntryDesc {
            binding: 2,
            visibility: ShaderStage::FRAGMENT,
            ty: BindingType::SamplerFiltering,
        },
    ];
    let bind_group_layout = backend
        .create_bind_group_layout("mp-quad-bind-group-layout", &bgl_entries)
        .map_err(|e| e.to_string())?;
    let sampler = backend
        .create_sampler(&SamplerDesc {
            label: "mp-quad-sampler",
            address_u: AddressMode::ClampToEdge,
            address_v: AddressMode::ClampToEdge,
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            compare: None,
        })
        .map_err(|e| {
            backend.destroy_bind_group_layout(bind_group_layout);
            e.to_string()
        })?;
    Ok((bind_group_layout, sampler))
}

fn quad_pipeline_desc<'a>(
    shader_source: &'a str,
    layouts: &'a [BindGroupLayoutId],
    buffers: &'a [mp_render::VertexBufferLayoutDesc<'a>],
    format: TextureFormat,
    blend: BlendMode2D,
) -> PipelineDesc<'a> {
    PipelineDesc {
        label: "mp-quad-pipeline",
        wgsl: shader_source,
        vertex_entry: "vs_main",
        fragment_entry: Some("fs_main"),
        bind_group_layouts: layouts,
        vertex_buffers: buffers,
        color_format: Some(format),
        blend: Some(blend.to_blend_desc()),
        color_write_mask: ColorWriteMask::ALL,
        cull_mode: CullMode::None,
        depth_stencil: None,
        sample_count: 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn phone_viewport_fits_inside_target() {
        let rect = phone_viewport(1000, 1000);
        assert!(rect.x >= 0.0 && rect.y >= 0.0);
        assert!(rect.width <= 1000.0 && rect.height <= 1000.0);
        assert!((rect.width / rect.height - 9.0 / 20.0).abs() < 1.0e-4);
    }

    #[test]
    fn fit_viewport_letterboxes_and_pillarboxes() {
        let wide = fit_viewport(200, 100, 1.0);
        assert!((wide.width - 100.0).abs() < 1.0e-4);
        assert!((wide.x - 50.0).abs() < 1.0e-4);

        let tall = fit_viewport(100, 200, 1.0);
        assert!((tall.height - 100.0).abs() < 1.0e-4);
        assert!((tall.y - 50.0).abs() < 1.0e-4);
    }

    #[test]
    fn viewport_uniform_is_48_bytes() {
        assert_eq!(core::mem::size_of::<ViewportUniform>(), 48);
    }
}
