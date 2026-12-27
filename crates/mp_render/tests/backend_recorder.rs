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
            fragment_entry: Some("fs_main"),
            bind_group_layouts: &[bgl],
            vertex_buffers: &[],
            color_format: Some(TextureFormat::Rgba8UnormSrgb),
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
            color: Some(ColorAttachmentDesc::clear(
                RenderTargetRef::Surface,
                Color::BLACK,
            )),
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
    assert_eq!(p.target, Some(RenderTargetRef::Surface));
    assert_eq!(p.color_load, Some(LoadOp::Clear(Color::BLACK)));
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

#[test]
fn depth_only_shadow_pass_and_msaa_surface_resolve_record_cleanly() {
    use mp_render::{
        CompareFunc, DepthBiasDesc, DepthStencilAttachmentDesc, DepthStencilDesc, StencilStateDesc,
        StoreOp,
    };

    let mut backend = HeadlessRecorderBackend::new();
    let shadow_tex = backend
        .create_texture(&TextureDesc {
            label: "shadow-atlas",
            width: 1024,
            height: 1024,
            format: TextureFormat::Depth32Float,
            usage: TextureUsage::RENDER_ATTACHMENT | TextureUsage::TEXTURE_BINDING,
            sample_count: 1,
        })
        .unwrap();
    let shadow_sampler = backend
        .create_sampler(&SamplerDesc {
            label: "shadow-cmp",
            compare: Some(CompareFunc::LessEqual),
            ..SamplerDesc::default()
        })
        .unwrap();
    let bgl = backend
        .create_bind_group_layout(
            "shadow-bgl",
            &[
                BindGroupLayoutEntryDesc {
                    binding: 0,
                    visibility: ShaderStage::FRAGMENT,
                    ty: BindingType::TextureDepth2D,
                },
                BindGroupLayoutEntryDesc {
                    binding: 1,
                    visibility: ShaderStage::FRAGMENT,
                    ty: BindingType::SamplerComparison,
                },
            ],
        )
        .unwrap();
    let shadow_pipe = backend
        .create_pipeline(&PipelineDesc {
            label: "shadow-pipe",
            wgsl: "@vertex fn vs_main() {}",
            vertex_entry: "vs_main",
            fragment_entry: None,
            bind_group_layouts: &[],
            vertex_buffers: &[],
            color_format: None,
            blend: None,
            color_write_mask: ColorWriteMask::EMPTY,
            cull_mode: CullMode::Back,
            depth_stencil: Some(DepthStencilDesc {
                format: TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: CompareFunc::LessEqual,
                stencil: StencilStateDesc::default(),
                bias: DepthBiasDesc {
                    constant: 2,
                    slope_scale: 2.0,
                    clamp: 0.0,
                },
            }),
            sample_count: 1,
        })
        .unwrap();
    let msaa_rt = backend
        .create_render_target(&RenderTargetDesc {
            label: "msaa-color",
            width: 64,
            height: 64,
            color_format: TextureFormat::Rgba8UnormSrgb,
            depth_format: Some(TextureFormat::Depth32Float),
            sample_count: 4,
            readable_by_shader: false,
            copy_src: false,
        })
        .unwrap();
    let msaa_pipe = backend
        .create_pipeline(&PipelineDesc {
            label: "msaa-pipe",
            wgsl: "@vertex fn vs_main() {} @fragment fn fs_main() {}",
            vertex_entry: "vs_main",
            fragment_entry: Some("fs_main"),
            bind_group_layouts: &[],
            vertex_buffers: &[],
            color_format: Some(TextureFormat::Rgba8UnormSrgb),
            blend: None,
            color_write_mask: ColorWriteMask::ALL,
            cull_mode: CullMode::Back,
            depth_stencil: Some(DepthStencilDesc {
                format: TextureFormat::Depth32Float,
                depth_write_enabled: true,
                depth_compare: CompareFunc::Greater,
                stencil: StencilStateDesc::default(),
                bias: DepthBiasDesc::default(),
            }),
            sample_count: 4,
        })
        .unwrap();

    let mut cmd = CommandList::new();
    {
        let mut pass = cmd.begin_pass(RenderPassDesc {
            label: "shadow",
            color: None,
            depth_stencil: Some(DepthStencilAttachmentDesc {
                texture: shadow_tex,
                depth_load: Some(LoadOp::Clear(1.0)),
                depth_store: Some(StoreOp::Store),
                stencil_load: None,
                stencil_store: None,
            }),
        });
        pass.set_pipeline(shadow_pipe);
        pass.draw(0..3, 0..1);
    }
    {
        let mut pass = cmd.begin_pass(RenderPassDesc {
            label: "msaa-main",
            color: Some(ColorAttachmentDesc {
                target: RenderTargetRef::Offscreen(msaa_rt.id),
                resolve_target: Some(RenderTargetRef::Surface),
                load: LoadOp::Clear(Color::BLACK),
                store: StoreOp::Discard,
            }),
            depth_stencil: Some(DepthStencilAttachmentDesc {
                texture: msaa_rt.depth_texture.unwrap(),
                depth_load: Some(LoadOp::Clear(0.0)),
                depth_store: Some(StoreOp::Discard),
                stencil_load: None,
                stencil_store: None,
            }),
        });
        pass.set_pipeline(msaa_pipe);
        pass.draw(0..3, 0..1);
    }
    backend.submit(&cmd).unwrap();
    let frame = backend.last_frame().unwrap();
    assert_eq!(frame.passes.len(), 2);
    assert_eq!(frame.passes[0].target, None);
    assert_eq!(frame.passes[0].color_load, None);
    assert!(frame.passes[0].depth_stencil.is_some());
    assert_eq!(
        frame.passes[1].resolve_target,
        Some(RenderTargetRef::Surface)
    );
    assert_eq!(frame.passes[1].color_store, Some(StoreOp::Discard));
    assert!(frame.passes[1].depth_stencil.is_some());

    backend.destroy_pipeline(msaa_pipe);
    backend.destroy_render_target(msaa_rt.id);
    backend.destroy_pipeline(shadow_pipe);
    backend.destroy_bind_group_layout(bgl);
    backend.destroy_sampler(shadow_sampler);
    backend.destroy_texture(shadow_tex);
}

#[test]
fn rejects_stale_handles_missing_depth_and_cross_arena_handles() {
    let mut a = HeadlessRecorderBackend::new();
    let mut b = HeadlessRecorderBackend::new();
    let b_tex = b
        .create_texture(&TextureDesc {
            label: "b-tex",
            width: 4,
            height: 4,
            format: TextureFormat::Depth32Float,
            usage: TextureUsage::RENDER_ATTACHMENT,
            sample_count: 1,
        })
        .unwrap();
    let b_buf = b
        .create_buffer(&BufferDesc {
            label: "b-buf",
            size: 64,
            usage: BufferUsage::VERTEX,
        })
        .unwrap();
    let b_bgl = b.create_bind_group_layout("b-bgl", &[]).unwrap();
    // Cross-arena handles must be rejected even with matching index/generation.
    assert!(a.write_buffer_immediate(b_buf, 0, &[1, 2, 3, 4]).is_err());
    assert!(a.create_bind_group("cross", b_bgl, &[]).is_err());

    let mut cmd = CommandList::new();
    cmd.begin_pass(RenderPassDesc {
        label: "bad-depth",
        color: None,
        depth_stencil: Some(mp_render::DepthStencilAttachmentDesc {
            texture: b_tex,
            depth_load: Some(LoadOp::Clear(0.0)),
            depth_store: Some(mp_render::StoreOp::Discard),
            stencil_load: None,
            stencil_store: None,
        }),
    })
    .finish();
    assert!(a.submit(&cmd).is_err());
    // Recording disabled must still validate handles.
    a.set_recording(false);
    assert!(a.submit(&cmd).is_err());
    a.set_recording(true);

    // Stale pipeline handle must be rejected.
    let pipe = a
        .create_pipeline(&PipelineDesc {
            label: "p",
            wgsl: "@vertex fn vs_main() {}",
            vertex_entry: "vs_main",
            fragment_entry: Some("fs_main"),
            bind_group_layouts: &[],
            vertex_buffers: &[],
            color_format: Some(TextureFormat::Rgba8UnormSrgb),
            blend: None,
            color_write_mask: ColorWriteMask::ALL,
            cull_mode: CullMode::None,
            depth_stencil: None,
            sample_count: 1,
        })
        .unwrap();
    a.destroy_pipeline(pipe);
    cmd.reset();
    {
        let mut pass = cmd.begin_pass(RenderPassDesc {
            label: "stale-pipe",
            color: Some(ColorAttachmentDesc::clear(
                RenderTargetRef::Surface,
                Color::BLACK,
            )),
            depth_stencil: None,
        });
        pass.set_pipeline(pipe);
    }
    assert!(a.submit(&cmd).is_err());
    b.destroy_bind_group_layout(b_bgl);
    b.destroy_buffer(b_buf);
    b.destroy_texture(b_tex);
}
