//! GLES3-safe SDF quad pipeline.
//!
//! One draw call per frame. Every `QuadInstance` is a vertex instance expanded
//! into a six-vertex quad by the vertex shader. The fragment shader evaluates a
//! rounded-box signed distance field, which gives crisp fills, circles and
//! borders at any resolution without a texture.

use crate::quad::QuadInstance;

/// Camera in canvas space. `x`/`y` is the world point shown at screen centre.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CameraView {
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
}

impl Default for CameraView {
    fn default() -> Self {
        Self {
            x: 0.0,
            y: 0.0,
            zoom: 1.0,
        }
    }
}

/// Sub-rectangle of the render target, in physical pixels. Used by
/// `mp preview --phone-frame` to letterbox the 9:20 content area.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ViewportRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct ViewportUniform {
    size: [f32; 4],
    camera: [f32; 4],
}

/// The default WGSL shader. `set_sdf_shader` can replace it at runtime.
pub const DEFAULT_SDF_SHADER: &str = r#"
struct Viewport {
    size: vec4<f32>,
    camera: vec4<f32>,
};

@group(0) @binding(0) var<uniform> viewport: Viewport;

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
};

struct VsOut {
    @builtin(position) position: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) half_size: vec2<f32>,
    @location(2) color_rgba: vec4<f32>,
    @location(3) corner_radii: vec4<f32>,
    @location(4) border_color: vec4<f32>,
    @location(5) params: vec4<f32>,
    @location(6) @interpolate(flat) mode: u32,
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
    let half_screen = max(viewport.size.xy * 0.5, vec2<f32>(1.0));
    let centered = (world.xy - viewport.camera.xy) * viewport.camera.z;
    let ndc = centered / half_screen;

    var out: VsOut;
    out.position = vec4<f32>(ndc.x, -ndc.y, 0.0, 1.0);
    out.local = corner;
    out.half_size = instance.uv_min_max.xy;
    out.color_rgba = instance.color_rgba;
    out.corner_radii = instance.corner_radii;
    out.border_color = instance.border_color;
    out.params = instance.params;
    out.mode = instance.flags.x;
    return out;
}

fn sd_round_box(p: vec2<f32>, half_size: vec2<f32>, radius: f32) -> f32 {
    let q = abs(p) - half_size + vec2<f32>(radius);
    return length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - radius;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    if (in.mode != 1u) {
        return in.color_rgba;
    }

    let half_size = max(in.half_size, vec2<f32>(0.0001));
    let radius = clamp(in.corner_radii.x, 0.0, min(half_size.x, half_size.y));
    let p = in.local * half_size;
    let distance = sd_round_box(p, half_size, radius);
    let aa = max(fwidth(distance), 0.0001);
    let outer = 1.0 - smoothstep(-aa, aa, distance);

    var colour = in.color_rgba;
    var alpha = outer * in.color_rgba.a;

    let border = max(in.params.x, 0.0);
    if (border > 0.0) {
        let inner = distance + border;
        let inner_alpha = 1.0 - smoothstep(-aa, aa, inner);
        colour = mix(in.border_color, in.color_rgba, inner_alpha);
        alpha = outer * mix(in.border_color.a, in.color_rgba.a, inner_alpha);
    }

    return vec4<f32>(colour.rgb, alpha);
}
"#;

/// Owns the SDF pipeline and its 32-byte viewport uniform.
pub struct SdfPipeline {
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    viewport_buffer: wgpu::Buffer,
}

impl SdfPipeline {
    pub fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        shader_source: &str,
    ) -> Result<Self, String> {
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);

        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mp-sdf-shader"),
            source: wgpu::ShaderSource::Wgsl(shader_source.into()),
        });

        let compilation = pollster::block_on(module.get_compilation_info());
        let errors: Vec<String> = compilation
            .messages
            .iter()
            .filter(|message| message.message_type == wgpu::CompilationMessageType::Error)
            .map(|message| message.message.clone())
            .collect();
        if !errors.is_empty() {
            let _ = pollster::block_on(scope.pop());
            return Err(errors.join("\n"));
        }

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mp-sdf-viewport-layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: wgpu::BufferSize::new(
                        core::mem::size_of::<ViewportUniform>() as u64,
                    ),
                },
                count: None,
            }],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mp-sdf-pipeline-layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        let buffers = [Some(QuadInstance::LAYOUT)];
        let targets = [Some(wgpu::ColorTargetState {
            format,
            blend: Some(wgpu::BlendState::ALPHA_BLENDING),
            write_mask: wgpu::ColorWrites::ALL,
        })];

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("mp-sdf-pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &buffers,
            },
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                strip_index_format: None,
                front_face: wgpu::FrontFace::Ccw,
                cull_mode: None,
                unclipped_depth: false,
                polygon_mode: wgpu::PolygonMode::Fill,
                conservative: false,
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &targets,
            }),
            multiview_mask: None,
            cache: None,
        });

        if let Some(error) = pollster::block_on(scope.pop()) {
            return Err(format!("{error:?}"));
        }

        let viewport_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mp-sdf-viewport"),
            size: core::mem::size_of::<ViewportUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mp-sdf-viewport-binding"),
            layout: &bind_group_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: viewport_buffer.as_entire_binding(),
            }],
        });

        Ok(Self {
            pipeline,
            bind_group,
            viewport_buffer,
        })
    }

    /// Record the SDF pass into `encoder`. The colour attachment is loaded, so
    /// the caller is expected to have cleared it to the scene background.
    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        view: &wgpu::TextureView,
        instances: &[QuadInstance],
        canvas: (u32, u32),
        camera: CameraView,
        viewport: Option<ViewportRect>,
    ) {
        if instances.is_empty() {
            return;
        }

        let uniform = ViewportUniform {
            size: [(canvas.0.max(1)) as f32, (canvas.1.max(1)) as f32, 0.0, 0.0],
            camera: [camera.x, camera.y, camera.zoom.max(0.0001), 0.0],
        };
        queue.write_buffer(&self.viewport_buffer, 0, bytemuck::bytes_of(&uniform));

        let bytes = bytemuck::cast_slice(instances);
        let vertex_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mp-sdf-instances"),
            size: bytes.len() as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&vertex_buffer, 0, bytes);

        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("mp-sdf-pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });

        if let Some(rect) = viewport {
            pass.set_viewport(rect.x, rect.y, rect.width, rect.height, 0.0, 1.0);
        }
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.bind_group, &[]);
        pass.set_vertex_buffer(0, vertex_buffer.slice(..));
        pass.draw(0..6, 0..instances.len() as u32);
    }
}

/// Fit a content rectangle with `content_aspect` (width / height) inside
/// `(width, height)` and centre it. The result never exceeds the target.
pub fn fit_viewport(width: u32, height: u32, content_aspect: f32) -> ViewportRect {
    let width = width as f32;
    let height = height.max(1) as f32;
    let aspect = if content_aspect.is_finite() && content_aspect > 0.0 {
        content_aspect
    } else {
        1.0
    };
    let window_aspect = width / height;
    if window_aspect > aspect {
        // Target is wider than the content: pillarbox.
        let content_width = height * aspect;
        ViewportRect {
            x: (width - content_width) * 0.5,
            y: 0.0,
            width: content_width,
            height,
        }
    } else {
        // Target is taller than the content: letterbox.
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quad::QUAD_FLAG_SDF;

    #[test]
    fn phone_viewport_fits_inside_target() {
        let rect = phone_viewport(1000, 1000);
        assert!(rect.x >= 0.0 && rect.y >= 0.0);
        assert!(rect.width <= 1000.0 && rect.height <= 1000.0);
        assert!((rect.width / rect.height - 9.0 / 20.0).abs() < 1.0e-4);
    }

    #[test]
    fn sdf_mode_constant_matches_shader() {
        assert_eq!(QUAD_FLAG_SDF, 1);
    }
}
