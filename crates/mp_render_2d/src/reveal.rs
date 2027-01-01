//! Offscreen `Rgba8Unorm` 2D reveal / fog-of-war mask pass (GLES3-safe).

use mp_core::Color;
use mp_render::{
    AddressMode, AsyncGpuBackend, BindGroupEntryDesc, BindGroupId, BindGroupLayoutEntryDesc,
    BindGroupLayoutId, BindingType, BlendModeDesc, BufferDesc, BufferId, BufferUsage,
    ColorAttachmentDesc, ColorWriteMask, CommandList, CullMode, FilterMode, GpuBackend,
    PipelineDesc, PipelineId, RenderPassDesc, RenderTargetDesc, RenderTargetInfo, RenderTargetRef,
    SamplerDesc, SamplerId, ShaderStage, TextureFormat, TextureId,
};

use crate::blend::BlendMode2D;
use crate::mask::MaskMode;
use crate::pipeline::{CameraView, ViewportRect};
use crate::polygon::PolygonBatch;
use crate::polygon_pipeline::PolygonPipeline;

const MASK_FORMAT: TextureFormat = TextureFormat::Rgba8Unorm;

const REVEAL_COMPOSITE_SHADER: &str = "
@group(0) @binding(0) var<uniform> fog_color: vec4<f32>;
@group(0) @binding(1) var mask_tex: texture_2d<f32>;
@group(0) @binding(2) var mask_sampler: sampler;
struct VsOut { @builtin(position) pos: vec4<f32>, @location(0) uv: vec2<f32> };
@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VsOut {
    var pos = array<vec2<f32>, 3>(vec2<f32>(-1.0, -1.0), vec2<f32>(3.0, -1.0), vec2<f32>(-1.0, 3.0));
    let p = pos[idx];
    return VsOut(vec4<f32>(p, 0.0, 1.0), vec2<f32>((p.x + 1.0) * 0.5, 1.0 - (p.y + 1.0) * 0.5));
}
@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let revealed = clamp(textureSample(mask_tex, mask_sampler, in.uv).r, 0.0, 1.0);
    return vec4<f32>(fog_color.rgb, fog_color.a * (1.0 - revealed));
}";

/// Offscreen reveal mask accumulator + fullscreen fog composite pass.
pub struct RevealMaskPass {
    mask_target: RenderTargetInfo,
    width: u32,
    height: u32,
    poly_pipeline: PolygonPipeline,
    composite_pipeline: PipelineId,
    composite_bgl: BindGroupLayoutId,
    composite_bg: BindGroupId,
    target_format: TextureFormat,
    fog_buffer: BufferId,
    sampler: SamplerId,
}

impl RevealMaskPass {
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    /// Create a new instance.
    pub fn new(
        backend: &mut impl AsyncGpuBackend,
        target_format: TextureFormat,
        width: u32,
        height: u32,
    ) -> Result<Self, String> {
        pollster::block_on(Self::new_async(backend, target_format, width, height))
    }

    /// New async.
    pub async fn new_async(
        backend: &mut impl AsyncGpuBackend,
        target_format: TextureFormat,
        width: u32,
        height: u32,
    ) -> Result<Self, String> {
        let poly_pipeline = PolygonPipeline::new_async(backend, MASK_FORMAT).await?;
        let width = width.max(1);
        let height = height.max(1);
        let mask_target = create_mask_rt(backend, width, height)?;
        let composite_bgl = backend
            .create_bind_group_layout(
                "mp-reveal-bgl",
                &[
                    BindGroupLayoutEntryDesc {
                        binding: 0,
                        visibility: ShaderStage::FRAGMENT,
                        ty: BindingType::UniformBuffer {
                            has_dynamic_offset: false,
                            min_binding_size: 16,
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
                ],
            )
            .map_err(|e| e.to_string())?;
        let composite_pipeline =
            build_composite_pipeline_async(backend, composite_bgl, target_format).await?;
        let fog_buffer = backend
            .create_buffer(&BufferDesc {
                label: "mp-reveal-fog-uniform",
                size: 16,
                usage: BufferUsage::UNIFORM | BufferUsage::COPY_DST,
            })
            .map_err(|e| e.to_string())?;
        let sampler = backend
            .create_sampler(&SamplerDesc {
                label: "mp-reveal-sampler",
                address_u: AddressMode::ClampToEdge,
                address_v: AddressMode::ClampToEdge,
                mag_filter: FilterMode::Linear,
                min_filter: FilterMode::Linear,
                compare: None,
            })
            .map_err(|e| e.to_string())?;
        let composite_bg = make_bg(
            backend,
            composite_bgl,
            fog_buffer,
            mask_target.color_texture,
            sampler,
        )?;
        Ok(Self {
            mask_target,
            width,
            height,
            poly_pipeline,
            composite_pipeline,
            composite_bgl,
            composite_bg,
            target_format,
            fog_buffer,
            sampler,
        })
    }

    /// Format.
    pub fn format(&self) -> TextureFormat {
        self.target_format
    }

    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    /// Rebuild for format.
    pub fn rebuild_for_format(
        &mut self,
        backend: &mut impl AsyncGpuBackend,
        format: TextureFormat,
    ) -> Result<(), String> {
        pollster::block_on(self.rebuild_for_format_async(backend, format))
    }

    /// Rebuild for format async.
    pub async fn rebuild_for_format_async(
        &mut self,
        backend: &mut impl AsyncGpuBackend,
        format: TextureFormat,
    ) -> Result<(), String> {
        if self.target_format == format {
            return Ok(());
        }
        let pipeline = build_composite_pipeline_async(backend, self.composite_bgl, format).await?;
        backend.destroy_pipeline(self.composite_pipeline);
        self.composite_pipeline = pipeline;
        self.target_format = format;
        Ok(())
    }

    /// Begin frame.
    pub fn begin_frame(&mut self) {
        self.poly_pipeline.begin_frame();
    }

    /// Resize.
    pub fn resize(&mut self, backend: &mut dyn GpuBackend, width: u32, height: u32) {
        let width = width.max(1);
        let height = height.max(1);
        if self.width == width && self.height == height {
            return;
        }
        let next_rt = match create_mask_rt(backend, width, height) {
            Ok(rt) => rt,
            Err(error) => {
                log::error!("reveal mask resize failed: {error}");
                return;
            }
        };
        let next_bg = match make_bg(
            backend,
            self.composite_bgl,
            self.fog_buffer,
            next_rt.color_texture,
            self.sampler,
        ) {
            Ok(bg) => bg,
            Err(error) => {
                backend.destroy_render_target(next_rt.id);
                log::error!("reveal bg resize failed: {error}");
                return;
            }
        };
        backend.destroy_bind_group(self.composite_bg);
        backend.destroy_render_target(self.mask_target.id);
        self.mask_target = next_rt;
        self.composite_bg = next_bg;
        self.width = width;
        self.height = height;
    }

    /// Accumulate reveal shapes into the offscreen mask (`clear_mask = false` keeps
    /// previously explored regions for persistent fog-of-war).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_reveal_shapes(
        &mut self,
        backend: &mut dyn GpuBackend,
        cmd: &mut CommandList,
        canvas: (u32, u32),
        camera: CameraView,
        batch: &PolygonBatch,
        clear_mask: bool,
    ) {
        let mask_ref = RenderTargetRef::Offscreen(self.mask_target.id);
        if clear_mask {
            cmd.clear_target("mp-reveal-clear", mask_ref, Color::new(0.0, 0.0, 0.0, 1.0));
        }
        self.poly_pipeline.record_ex(
            backend,
            cmd,
            mask_ref,
            canvas,
            camera,
            None::<ViewportRect>,
            batch,
            BlendMode2D::Additive,
            MaskMode::None,
            None,
            0,
        );
    }

    /// Composite fog over `target` wherever the reveal mask is dark.
    pub fn composite_fog(
        &self,
        cmd: &mut CommandList,
        target: RenderTargetRef,
        fog_color: [f32; 4],
    ) {
        cmd.upload_buffer(self.fog_buffer, 0, bytemuck::bytes_of(&fog_color));
        let mut pass = cmd.begin_pass(RenderPassDesc {
            label: "mp-reveal-composite-pass",
            color: Some(ColorAttachmentDesc::load(target)),
            depth_stencil: None,
        });
        pass.set_pipeline(self.composite_pipeline);
        pass.set_bind_group(0, self.composite_bg, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Mask target.
    pub fn mask_target(&self) -> RenderTargetInfo {
        self.mask_target
    }

    /// Destroy.
    pub fn destroy(self, backend: &mut dyn GpuBackend) {
        backend.destroy_bind_group(self.composite_bg);
        backend.destroy_pipeline(self.composite_pipeline);
        backend.destroy_bind_group_layout(self.composite_bgl);
        backend.destroy_buffer(self.fog_buffer);
        backend.destroy_sampler(self.sampler);
        backend.destroy_render_target(self.mask_target.id);
        self.poly_pipeline.destroy(backend);
    }
}

async fn build_composite_pipeline_async(
    backend: &mut impl AsyncGpuBackend,
    bgl: BindGroupLayoutId,
    format: TextureFormat,
) -> Result<PipelineId, String> {
    let layouts = [bgl];
    backend
        .create_pipeline_checked_async(&PipelineDesc {
            label: "mp-reveal-composite",
            wgsl: REVEAL_COMPOSITE_SHADER,
            vertex_entry: "vs_main",
            fragment_entry: Some("fs_main"),
            bind_group_layouts: &layouts,
            vertex_buffers: &[],
            color_format: Some(format),
            blend: Some(BlendModeDesc::Alpha),
            color_write_mask: ColorWriteMask::ALL,
            cull_mode: CullMode::None,
            depth_stencil: None,
            sample_count: 1,
        })
        .await
        .map_err(|e| e.to_string())
}

fn create_mask_rt(
    backend: &mut dyn GpuBackend,
    w: u32,
    h: u32,
) -> Result<RenderTargetInfo, String> {
    backend
        .create_render_target(&RenderTargetDesc {
            label: "mp-reveal-mask",
            width: w,
            height: h,
            color_format: MASK_FORMAT,
            depth_format: None,
            sample_count: 1,
            readable_by_shader: true,
            copy_src: false,
        })
        .map_err(|e| e.to_string())
}

fn make_bg(
    backend: &mut dyn GpuBackend,
    layout: BindGroupLayoutId,
    fog: BufferId,
    texture: TextureId,
    sampler: SamplerId,
) -> Result<BindGroupId, String> {
    backend
        .create_bind_group(
            "mp-reveal-bg",
            layout,
            &[
                BindGroupEntryDesc::Buffer {
                    binding: 0,
                    buffer: fog,
                    offset: 0,
                    size: 16,
                },
                BindGroupEntryDesc::Texture {
                    binding: 1,
                    texture,
                },
                BindGroupEntryDesc::Sampler {
                    binding: 2,
                    sampler,
                },
            ],
        )
        .map_err(|e| e.to_string())
}
