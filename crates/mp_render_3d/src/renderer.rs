use mp_core::Color;
use mp_render::{FrameContext, GpuContext, RenderPipeline};

use crate::camera::IDENTITY;
use crate::mesh::{Mesh3D, cube};
use crate::pipeline::Pipeline3D;
use crate::shader::DEFAULT_3D_SHADER;
use crate::textured::{DEFAULT_3D_TEXTURED_SHADER, Pipeline3DConfig, Texture3D};
use crate::uniforms::{DirectionalLight, ObjectUniform, SceneUniform};

/// Depth attachment load/store policy for a 3D render pass.
#[derive(Clone, Copy, Debug)]
pub struct DepthOps3D {
    pub load: wgpu::LoadOp<f32>,
    pub store: wgpu::StoreOp,
}

impl DepthOps3D {
    pub const CLEAR_DISCARD: Self = Self {
        load: wgpu::LoadOp::Clear(1.0),
        store: wgpu::StoreOp::Discard,
    };
    pub const CLEAR_STORE: Self = Self {
        load: wgpu::LoadOp::Clear(1.0),
        store: wgpu::StoreOp::Store,
    };
    pub const LOAD_STORE: Self = Self {
        load: wgpu::LoadOp::Load,
        store: wgpu::StoreOp::Store,
    };
}

pub(super) struct DepthTarget {
    pub(super) view: wgpu::TextureView,
    pub(super) size: (u32, u32),
}

/// Owns the 3D pipeline, uniforms, mesh and a resize-aware depth buffer.
pub struct Renderer3D {
    pipeline: Pipeline3D,
    config: Pipeline3DConfig,
    format: wgpu::TextureFormat,
    scene_buffer: wgpu::Buffer,
    object_buffer: wgpu::Buffer,
    scene_bind_group: wgpu::BindGroup,
    object_bind_group: wgpu::BindGroup,
    default_texture: Option<Texture3D>,
    custom_texture: Option<(wgpu::TextureView, wgpu::Sampler)>,
    texture_bind_group: Option<wgpu::BindGroup>,
    mesh: Mesh3D,
    scene: SceneUniform,
    object: ObjectUniform,
    pub(super) depth: Option<DepthTarget>,
    pub(super) failed_depth: Option<(u32, u32)>,
    pub(super) failed_format: Option<wgpu::TextureFormat>,
    pub(super) pending_depth_check: Option<crate::depth::PendingDepthCheck>,
}

impl Renderer3D {
    pub const DEFAULT_CLEAR_COLOR: Color = Color::rgb(0.15170372, 0.15170372, 0.24780053);

    /// Whether the most recent depth-target allocation or validation failed.
    pub fn depth_failed(&self) -> bool {
        self.failed_depth.is_some()
    }

    /// The last target format whose rebuild failed, if any.
    pub fn failed_format(&self) -> Option<wgpu::TextureFormat> {
        self.failed_format
    }

    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Result<Self, String> {
        pollster::block_on(Self::new_async(device, format))
    }

    /// Create a renderer asynchronously for the given target format.
    pub async fn new_async(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
    ) -> Result<Self, String> {
        Self::create_async(device, None, format, Pipeline3DConfig::default()).await
    }

    /// Create a renderer with optional texturing or alpha blending.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn with_config(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        config: Pipeline3DConfig,
    ) -> Result<Self, String> {
        pollster::block_on(Self::with_config_async(device, queue, format, config))
    }

    /// Create a configured renderer asynchronously.
    pub async fn with_config_async(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        format: wgpu::TextureFormat,
        config: Pipeline3DConfig,
    ) -> Result<Self, String> {
        Self::create_async(device, Some(queue), format, config).await
    }

    async fn create_async(
        device: &wgpu::Device,
        queue: Option<&wgpu::Queue>,
        format: wgpu::TextureFormat,
        config: Pipeline3DConfig,
    ) -> Result<Self, String> {
        let shader = if config.textured {
            DEFAULT_3D_TEXTURED_SHADER
        } else {
            DEFAULT_3D_SHADER
        };
        let pipeline = Pipeline3D::new_with_config_async(device, format, shader, config).await?;
        let scene_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mp-3d-scene"),
            size: core::mem::size_of::<SceneUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let object_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mp-3d-object"),
            size: core::mem::size_of::<ObjectUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let (scene_bind_group, object_bind_group) =
            Self::bind_groups(device, &pipeline, &scene_buffer, &object_buffer);
        let default_texture = if config.textured {
            queue.map(|q| Texture3D::white_1x1(device, q))
        } else {
            None
        };
        let texture_bind_group = match (pipeline.texture_layout.as_ref(), default_texture.as_ref())
        {
            (Some(layout), Some(tex)) => Some(Self::texture_bind_group(
                device,
                layout,
                &tex.view,
                &tex.sampler,
            )),
            _ => None,
        };
        let (vertices, indices) = cube(1.0);
        let mesh = Mesh3D::from_raw(device, &vertices, &indices);
        let scene = SceneUniform::new(
            &crate::camera::Camera3D::default(),
            1.0,
            &DirectionalLight::default(),
        );
        let object = ObjectUniform::new(IDENTITY, [0.8, 0.8, 0.8, 1.0], 32.0, 0.5);
        Ok(Self {
            pipeline,
            config,
            format,
            scene_buffer,
            object_buffer,
            scene_bind_group,
            object_bind_group,
            default_texture,
            custom_texture: None,
            texture_bind_group,
            mesh,
            scene,
            object,
            depth: None,
            failed_depth: None,
            failed_format: None,
            pending_depth_check: None,
        })
    }

    fn texture_bind_group(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        view: &wgpu::TextureView,
        sampler: &wgpu::Sampler,
    ) -> wgpu::BindGroup {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mp-3d-texture-bind-group"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        })
    }

    /// Bind a custom base-color texture (requires `config.textured == true`).
    pub fn set_texture(&mut self, device: &wgpu::Device, texture: &Texture3D) {
        if let Some(layout) = self.pipeline.texture_layout.as_ref() {
            self.custom_texture = Some((texture.view.clone(), texture.sampler.clone()));
            self.texture_bind_group = Some(Self::texture_bind_group(
                device,
                layout,
                &texture.view,
                &texture.sampler,
            ));
        } else {
            self.custom_texture = None;
            self.texture_bind_group = None;
        }
    }

    pub(super) fn sample_count(&self) -> u32 {
        self.config.sample_count
    }

    fn bind_groups(
        device: &wgpu::Device,
        pipeline: &Pipeline3D,
        scene_buffer: &wgpu::Buffer,
        object_buffer: &wgpu::Buffer,
    ) -> (wgpu::BindGroup, wgpu::BindGroup) {
        let scene_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mp-3d-scene-bind-group"),
            layout: &pipeline.scene_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: scene_buffer.as_entire_binding(),
            }],
        });
        let object_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mp-3d-object-bind-group"),
            layout: &pipeline.object_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: object_buffer.as_entire_binding(),
            }],
        });
        (scene_bind_group, object_bind_group)
    }

    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn rebuild_for_format(
        &mut self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
    ) -> Result<(), String> {
        if self.format == format {
            return Ok(());
        }
        pollster::block_on(self.rebuild_for_format_async(device, format))
    }

    /// Build and validate a candidate pipeline and bindings before replacing
    /// live state. A rejected format keeps the previous pipeline, uniforms,
    /// depth buffer, and texture bindings intact.
    pub async fn rebuild_for_format_async(
        &mut self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
    ) -> Result<(), String> {
        if self.format == format {
            return Ok(());
        }
        let shader = if self.config.textured {
            DEFAULT_3D_TEXTURED_SHADER
        } else {
            DEFAULT_3D_SHADER
        };
        let pipeline =
            match Pipeline3D::new_with_config_async(device, format, shader, self.config).await {
                Ok(pipeline) => pipeline,
                Err(error) => {
                    self.failed_format = Some(format);
                    return Err(error);
                }
            };
        let (scene_bind_group, object_bind_group) =
            Self::bind_groups(device, &pipeline, &self.scene_buffer, &self.object_buffer);
        let mut clear_custom_texture = false;
        let texture_bind_group = match pipeline.texture_layout.as_ref() {
            Some(layout) => {
                if let Some((view, sampler)) = self.custom_texture.as_ref() {
                    Some(Self::texture_bind_group(device, layout, view, sampler))
                } else {
                    self.default_texture.as_ref().map(|tex| {
                        Self::texture_bind_group(device, layout, &tex.view, &tex.sampler)
                    })
                }
            }
            None => {
                clear_custom_texture = true;
                None
            }
        };
        self.scene_bind_group = scene_bind_group;
        self.object_bind_group = object_bind_group;
        self.texture_bind_group = texture_bind_group;
        if clear_custom_texture {
            self.custom_texture = None;
        }
        self.pipeline = pipeline;
        self.format = format;
        self.failed_format = None;
        Ok(())
    }

    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    pub fn mesh(&self) -> &Mesh3D {
        &self.mesh
    }

    pub fn set_mesh(&mut self, mesh: Mesh3D) {
        self.mesh = mesh;
    }

    pub fn set_scene_uniform(&mut self, scene: SceneUniform) {
        self.scene = scene;
    }

    pub fn set_object_uniform(&mut self, object: ObjectUniform) {
        self.object = object;
    }

    pub fn scene_uniform(&self) -> &SceneUniform {
        &self.scene
    }

    pub fn object_uniform(&self) -> &ObjectUniform {
        &self.object
    }

    /// Upload uniforms and draw the mesh with a cleared depth buffer.
    pub fn draw_frame(
        &mut self,
        gpu: &GpuContext,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        width: u32,
        height: u32,
        color_load: wgpu::LoadOp<wgpu::Color>,
    ) {
        self.draw_frame_over(
            gpu,
            encoder,
            target,
            width,
            height,
            color_load,
            DepthOps3D::CLEAR_DISCARD,
        );
    }

    /// Upload uniforms and draw the mesh with explicit color and depth ops.
    #[allow(clippy::too_many_arguments)]
    pub fn draw_frame_over(
        &mut self,
        gpu: &GpuContext,
        encoder: &mut wgpu::CommandEncoder,
        target: &wgpu::TextureView,
        width: u32,
        height: u32,
        color_load: wgpu::LoadOp<wgpu::Color>,
        depth_ops: DepthOps3D,
    ) {
        self.poll_depth_check(&gpu.device);
        let failed = self.failed_depth == Some((width.max(1), height.max(1)));
        if failed
            || self
                .ensure_depth(&gpu.device, width, height)
                .inspect_err(|e| log::error!("3D depth: {e}"))
                .is_err()
            || self.depth.is_none()
        {
            if self.depth_failed() {
                gpu.mark_depth_failed();
            }
            if let wgpu::LoadOp::Clear(_) = color_load {
                let _clear = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("mp-3d-fallback-clear"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: target,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: color_load,
                            store: wgpu::StoreOp::Store,
                        },
                    })],
                    ..Default::default()
                });
            }
            return;
        }
        gpu.queue
            .write_buffer(&self.scene_buffer, 0, bytemuck::bytes_of(&self.scene));
        gpu.queue
            .write_buffer(&self.object_buffer, 0, bytemuck::bytes_of(&self.object));
        let Some(depth) = self.depth.as_ref() else {
            return;
        };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("mp-3d-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: target,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: color_load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                view: &depth.view,
                depth_ops: Some(wgpu::Operations {
                    load: depth_ops.load,
                    store: depth_ops.store,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(self.pipeline.pipeline());
        pass.set_bind_group(0, &self.scene_bind_group, &[]);
        pass.set_bind_group(1, &self.object_bind_group, &[]);
        if let Some(tex_bg) = self.texture_bind_group.as_ref() {
            pass.set_bind_group(2, tex_bg, &[]);
        }
        pass.set_vertex_buffer(0, self.mesh.vertex_buffer.slice(..));
        pass.set_index_buffer(self.mesh.index_buffer.slice(..), wgpu::IndexFormat::Uint32);
        pass.draw_indexed(0..self.mesh.index_count, 0, 0..1);
    }
}

impl RenderPipeline for Renderer3D {
    fn clears_color(&self) -> bool {
        true
    }

    fn name(&self) -> &'static str {
        "mp-render-3d"
    }

    fn draw(&mut self, frame: &mut FrameContext<'_>) {
        if self.format() != frame.format {
            #[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
            {
                self.failed_format = Some(frame.format);
                log::error!(
                    "Synchronous 3D format rebuild is unsupported in browsers; \
                     browser hosts must await Renderer3D::rebuild_for_format_async \
                     before drawing to {:?}",
                    frame.format
                );
                return;
            }
            #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
            {
                if self.failed_format == Some(frame.format) {
                    if frame.clear_this_pass {
                        let _clear = frame
                            .encoder
                            .begin_render_pass(&wgpu::RenderPassDescriptor {
                                label: Some("mp-3d-format-fallback-clear"),
                                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                    view: frame.view,
                                    depth_slice: None,
                                    resolve_target: None,
                                    ops: wgpu::Operations {
                                        load: wgpu::LoadOp::Clear(mp_render::to_wgpu_color(
                                            frame.clear_color,
                                        )),
                                        store: wgpu::StoreOp::Store,
                                    },
                                })],
                                ..Default::default()
                            });
                    }
                    return;
                }
                if let Err(error) = self.rebuild_for_format(frame.device, frame.format) {
                    log::error!("3D format rebuild: {error}");
                    if frame.clear_this_pass {
                        let _clear = frame
                            .encoder
                            .begin_render_pass(&wgpu::RenderPassDescriptor {
                                label: Some("mp-3d-format-fallback-clear"),
                                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                                    view: frame.view,
                                    depth_slice: None,
                                    resolve_target: None,
                                    ops: wgpu::Operations {
                                        load: wgpu::LoadOp::Clear(mp_render::to_wgpu_color(
                                            frame.clear_color,
                                        )),
                                        store: wgpu::StoreOp::Store,
                                    },
                                })],
                                ..Default::default()
                            });
                    }
                    return;
                }
            }
        }
        let load = if frame.clear_this_pass {
            wgpu::LoadOp::Clear(mp_render::to_wgpu_color(frame.clear_color))
        } else {
            wgpu::LoadOp::Load
        };
        self.draw_frame(
            frame.gpu,
            frame.encoder,
            frame.view,
            frame.width,
            frame.height,
            load,
        );
    }
}

#[test]
fn matching_draw_keeps_pipeline_and_depth() {
    let mut h = mp_render_2d::HeadlessRenderer::new(32, 32).unwrap();
    let mut r = Renderer3D::new(&h.gpu().device, wgpu::TextureFormat::Rgba8UnormSrgb).unwrap();
    r.ensure_depth(&h.gpu().device, 32, 32).unwrap();
    let pipeline = r.pipeline.pipeline().clone();
    let depth = r.depth.as_ref().unwrap().view.clone();
    h.render_with(Color::BLACK, |gpu, encoder, view, _, _| {
        r.draw(&mut FrameContext {
            gpu,
            device: &gpu.device,
            queue: &gpu.queue,
            encoder,
            view,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            width: 32,
            height: 32,
            clear_this_pass: false,
            clear_color: Color::BLACK,
        });
    });
    assert_eq!(r.pipeline.pipeline(), &pipeline);
    assert_eq!(r.depth.as_ref().unwrap().view, depth);
    assert!(r.pending_depth_check.is_none());
}

#[test]
fn failed_format_latches_and_clears_on_valid_format() {
    let mut h = mp_render_2d::HeadlessRenderer::new(16, 16).unwrap();
    let mut r = Renderer3D::new(&h.gpu().device, wgpu::TextureFormat::Rgba8UnormSrgb).unwrap();
    r.failed_format = Some(wgpu::TextureFormat::Bgra8UnormSrgb);
    h.render_with(Color::BLACK, |gpu, encoder, view, _, _| {
        r.draw(&mut FrameContext {
            gpu,
            device: &gpu.device,
            queue: &gpu.queue,
            encoder,
            view,
            format: wgpu::TextureFormat::Bgra8UnormSrgb,
            width: 16,
            height: 16,
            clear_this_pass: true,
            clear_color: Color::BLACK,
        });
    });
    assert_eq!(r.failed_format, Some(wgpu::TextureFormat::Bgra8UnormSrgb));
    assert_eq!(r.format(), wgpu::TextureFormat::Rgba8UnormSrgb);
    assert!(
        r.rebuild_for_format(&h.gpu().device, wgpu::TextureFormat::Rgba8Unorm)
            .is_ok()
    );
    assert!(r.failed_format.is_none());
}
