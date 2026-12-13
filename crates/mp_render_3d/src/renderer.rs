use mp_core::Color;
use mp_render::{FrameContext, GpuContext, RenderPipeline};

use crate::camera::IDENTITY;
use crate::mesh::{Mesh3D, cube};
use crate::pipeline::{DEPTH_FORMAT, Pipeline3D};
use crate::shader::DEFAULT_3D_SHADER;
use crate::uniforms::{DirectionalLight, ObjectUniform, SceneUniform};

struct DepthTarget {
    view: wgpu::TextureView,
    size: (u32, u32),
}

/// Owns the 3D pipeline, uniforms, mesh and a resize-aware depth buffer.
pub struct Renderer3D {
    pipeline: Pipeline3D,
    format: wgpu::TextureFormat,
    scene_buffer: wgpu::Buffer,
    object_buffer: wgpu::Buffer,
    scene_bind_group: wgpu::BindGroup,
    object_bind_group: wgpu::BindGroup,
    mesh: Mesh3D,
    scene: SceneUniform,
    object: ObjectUniform,
    depth: Option<DepthTarget>,
    failed_depth: Option<(u32, u32)>,
}

impl Renderer3D {
    pub const DEFAULT_CLEAR_COLOR: Color = Color::rgb(0.15170372, 0.15170372, 0.24780053);
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Result<Self, String> {
        let pipeline = Pipeline3D::new(device, format, DEFAULT_3D_SHADER)?;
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
            format,
            scene_buffer,
            object_buffer,
            scene_bind_group,
            object_bind_group,
            mesh,
            scene,
            object,
            depth: None,
            failed_depth: None,
        })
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

    pub fn rebuild_for_format(
        &mut self,
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
    ) -> Result<(), String> {
        if self.format != format {
            let pipeline = Pipeline3D::new(device, format, DEFAULT_3D_SHADER)?;
            (self.scene_bind_group, self.object_bind_group) =
                Self::bind_groups(device, &pipeline, &self.scene_buffer, &self.object_buffer);
            self.pipeline = pipeline;
            self.format = format;
        }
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

    /// (Re)create the `Depth24Plus` target only when the size changes.
    pub fn ensure_depth(
        &mut self,
        device: &wgpu::Device,
        width: u32,
        height: u32,
    ) -> Result<(), String> {
        let size = (width.max(1), height.max(1));
        self.failed_depth = None;
        if self.depth.as_ref().is_some_and(|depth| depth.size == size) {
            return Ok(());
        }
        let texture = mp_render::create_texture(
            device,
            &wgpu::TextureDescriptor {
                label: Some("mp-3d-depth"),
                size: wgpu::Extent3d {
                    width: size.0,
                    height: size.1,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
                view_formats: &[],
                texture_binding_view_dimension: None,
            },
        )
        .inspect_err(|_| self.failed_depth = Some(size))?;
        self.depth = Some(DepthTarget {
            view: texture.create_view(&wgpu::TextureViewDescriptor::default()),
            size,
        });
        Ok(())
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
        let failed = self.failed_depth == Some((width.max(1), height.max(1)));
        if failed
            || self
                .ensure_depth(&gpu.device, width, height)
                .inspect_err(|e| log::error!("3D depth: {e}"))
                .is_err()
        {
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
                    load: wgpu::LoadOp::Clear(1.0),
                    store: wgpu::StoreOp::Discard,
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

#[cfg(test)]
fn depth_test(fail: bool) {
    let h = mp_render_2d::HeadlessRenderer::new(8, 8).unwrap();
    let d = &h.gpu().device;
    let mut r = Renderer3D::new(d, wgpu::TextureFormat::Rgba8UnormSrgb).unwrap();
    r.ensure_depth(d, 8, 8).unwrap();
    let old = r.depth.as_ref().unwrap().view.clone();
    assert_eq!(
        r.ensure_depth(d, if fail { u32::MAX } else { 8 }, 8)
            .is_err(),
        fail
    );
    assert_eq!(r.depth.as_ref().unwrap().view, old);
    if fail {
        assert_eq!(r.failed_depth, Some((u32::MAX, 8)));
        r.ensure_depth(d, 8, 8).unwrap();
        assert_eq!(r.failed_depth, None);
    }
}
#[test]
fn depth_resize_failure_preserves_previous_valid_target() {
    depth_test(true);
}
#[test]
fn unchanged_depth_size_reuses_target() {
    depth_test(false);
}

#[test]
fn format_rebuild_keeps_mesh_depth_and_uniforms() {
    let h = mp_render_2d::HeadlessRenderer::new(8, 8).unwrap();
    let d = &h.gpu().device;
    let mut r = Renderer3D::new(d, wgpu::TextureFormat::Rgba8UnormSrgb).unwrap();
    r.ensure_depth(d, 8, 8).unwrap();
    let view = r.depth.as_ref().unwrap().view.clone();
    let buffer = r.object_buffer.clone();
    r.rebuild_for_format(d, wgpu::TextureFormat::Rgba8Unorm)
        .unwrap();
    assert_eq!(r.format(), wgpu::TextureFormat::Rgba8Unorm);
    assert_eq!(r.depth.unwrap().view, view);
    assert_eq!(r.object_buffer, buffer);
}
