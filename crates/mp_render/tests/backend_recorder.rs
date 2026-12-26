//! GPU-free tests for generational handles, `GpuBackend`, and `HeadlessRecorderBackend`.

use mp_render::{
    BindGroupEntryDesc, BindGroupLayoutEntryDesc, BindingType, BlendModeDesc, BufferDesc,
    BufferUsage, Color, ColorAttachmentDesc, ColorWriteMask, CommandList, CullMode, GpuBackend,
    HeadlessRecorderBackend, IndexFormat, LoadOp, PipelineDesc, RecordedDrawKind, RenderPassDesc,
    RenderTargetDesc, RenderTargetRef, SamplerDesc, Scissor, ShaderStage, TextureDesc,
    TextureFormat, TextureUsage, Viewport,
};

#[test]
fn handles_reject_stale_generations_and_track_live_counts() {
    let mut backend = HeadlessRecorderBackend::new();
    let b1 = backend
        .create_buffer(&BufferDesc {
            label: "v",
            size: 64,
            usage: BufferUsage::VERTEX,
        })
        .unwrap();
    assert_eq!(backend.live_buffers(), 1);
    backend.destroy_buffer(b1);
    assert_eq!(backend.live_buffers(), 0);
    // Double destroy is a safe no-op.
    backend.destroy_buffer(b1);
    assert_eq!(backend.live_buffers(), 0);
    // Stale handle fails write check.
    assert!(
        backend
            .write_buffer_immediate(b1, 0, &[1, 2, 3, 4])
            .is_err()
    );

    let b2 = backend
        .create_buffer(&BufferDesc {
            label: "v2",
            size: 64,
            usage: BufferUsage::VERTEX,
        })
        .unwrap();
    assert_eq!(b1.index(), b2.index());
    assert_ne!(b1.generation(), b2.generation());
    assert!(
        backend
            .write_buffer_immediate(b1, 0, &[1, 2, 3, 4])
            .is_err()
    );
    assert!(backend.write_buffer_immediate(b2, 0, &[1, 2, 3, 4]).is_ok());

    let rt = backend
        .create_render_target(&RenderTargetDesc {
            label: "minimap",
            width: 128,
            height: 128,
            color_format: TextureFormat::Rgba8UnormSrgb,
            depth_format: Some(TextureFormat::Depth24Plus),
            sample_count: 1,
            readable_by_shader: true,
            copy_src: false,
        })
        .unwrap();
    assert_eq!(backend.live_render_targets(), 1);
    assert_eq!(backend.live_textures(), 2);
    assert_eq!(backend.render_target_info(rt.id), Some(rt));
    backend.destroy_render_target(rt.id);
    assert_eq!(backend.live_render_targets(), 0);
    assert_eq!(backend.live_textures(), 0);
    assert!(backend.render_target_info(rt.id).is_none());
}

#[test]
fn headless_recorder_captures_exact_pass_and_draw_order() {
    let mut backend = HeadlessRecorderBackend::new();
    let buf = backend
        .create_buffer(&BufferDesc {
            label: "u",
            size: 256,
            usage: BufferUsage::UNIFORM | BufferUsage::COPY_DST,
        })
        .unwrap();
    let vb = backend
        .create_buffer(&BufferDesc {
            label: "vb",
            size: 256,
            usage: BufferUsage::VERTEX | BufferUsage::COPY_DST,
        })
        .unwrap();
    let ib = backend
        .create_buffer(&BufferDesc {
            label: "ib",
            size: 64,
            usage: BufferUsage::INDEX | BufferUsage::COPY_DST,
        })
        .unwrap();
    let tex = backend
        .create_texture(&TextureDesc {
            label: "tex",
            width: 4,
            height: 4,
            format: TextureFormat::Rgba8UnormSrgb,
            usage: TextureUsage::TEXTURE_BINDING | TextureUsage::COPY_DST,
            sample_count: 1,
        })
        .unwrap();
    let samp = backend.create_sampler(&SamplerDesc::default()).unwrap();
    let bgl = backend
        .create_bind_group_layout(
            "bgl",
            &[
                BindGroupLayoutEntryDesc {
                    binding: 0,
                    visibility: ShaderStage::VERTEX_FRAGMENT,
                    ty: BindingType::UniformBuffer {
                        has_dynamic_offset: true,
                        min_binding_size: 48,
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
        .unwrap();
    let bg = backend
        .create_bind_group(
            "bg",
            bgl,
            &[
                BindGroupEntryDesc::Buffer {
                    binding: 0,
                    buffer: buf,
                    offset: 0,
                    size: 48,
                },
                BindGroupEntryDesc::Texture {
                    binding: 1,
                    texture: tex,
                },
                BindGroupEntryDesc::Sampler {
                    binding: 2,
                    sampler: samp,
                },
            ],
        )
        .unwrap();
    let pipe = backend
        .create_pipeline(&PipelineDesc {
            label: "test-pipe",
            wgsl: "@vertex fn vs_main() {}",
            vertex_entry: "vs_main",
            fragment_entry: "fs_main",
            bind_group_layouts: &[bgl],
            vertex_buffers: &[],
            color_format: TextureFormat::Rgba8UnormSrgb,
            blend: Some(BlendModeDesc::Alpha),
            color_write_mask: ColorWriteMask::ALL,
            cull_mode: CullMode::None,
            depth_stencil: None,
            sample_count: 1,
        })
        .unwrap();

    let mut cmd = CommandList::new();
    cmd.upload_buffer(buf, 0, &[42; 16]);
    {
        let mut pass = cmd.begin_pass(RenderPassDesc {
            label: "main",
            color: ColorAttachmentDesc::clear(RenderTargetRef::Surface, Color::BLACK),
            depth_stencil: None,
        });
        pass.set_viewport(Viewport {
            x: 0.0,
            y: 0.0,
            width: 320.0,
            height: 240.0,
            min_depth: 0.0,
            max_depth: 1.0,
        });
        pass.set_scissor(Scissor {
            x: 10,
            y: 20,
            width: 100,
            height: 80,
        });
        pass.set_pipeline(pipe);
        pass.set_bind_group(0, bg, &[256]);
        pass.set_vertex_buffer(0, vb, 0, 128);
        pass.set_index_buffer(ib, 0, 24, IndexFormat::Uint32);
        pass.draw(0..6, 0..3);
        pass.draw_indexed(0..6, 0, 0..1);
    }

    backend.submit(&cmd).unwrap();
    let frame = backend.last_frame().expect("recorded frame");
    assert_eq!(frame.uploads.len(), 1);
    assert_eq!(frame.uploads[0].byte_len, 16);
    assert_eq!(frame.passes.len(), 1);
    let p = &frame.passes[0];
    assert_eq!(p.label, "main");
    assert_eq!(p.target, RenderTargetRef::Surface);
    assert_eq!(p.color_load, LoadOp::Clear(Color::BLACK));
    assert_eq!(p.draws.len(), 2);
    assert_eq!(p.draws[0].pipeline_label, "test-pipe");
    assert_eq!(p.draws[0].bind_groups[0].unwrap().dynamic_offsets[0], 256);
    assert_eq!(
        p.draws[0].kind,
        RecordedDrawKind::Draw {
            vertices: 0..6,
            instances: 0..3
        }
    );
    assert_eq!(
        p.draws[1].kind,
        RecordedDrawKind::DrawIndexed {
            indices: 0..6,
            base_vertex: 0,
            instances: 0..1
        }
    );
}
