//! Command-list pass encoding and pipeline construction for [`WgpuBackend`].

use crate::RenderError;
use crate::backend_wgpu::WgpuStore;
use crate::backend_wgpu_convert as conv;
use crate::command_list::{CommandList, DrawCmd, RecordedPass};
use crate::handles::RenderTargetRef;
use crate::types::PipelineDesc;

fn resolve_color_view<'a>(
    store: &'a WgpuStore,
    surface_view: Option<&'a wgpu::TextureView>,
    target: RenderTargetRef,
) -> Result<&'a wgpu::TextureView, RenderError> {
    match target {
        RenderTargetRef::Surface => {
            if let Some(view) = surface_view {
                Ok(view)
            } else if let Some(rt_id) = store.surface_target {
                let info = store
                    .targets
                    .get(rt_id.index(), rt_id.generation())
                    .ok_or_else(|| RenderError::Readback("surface target destroyed".into()))?;
                store
                    .textures
                    .get(info.color_texture.index(), info.color_texture.generation())
                    .map(|t| &t.view)
                    .ok_or_else(|| RenderError::Readback("surface color texture missing".into()))
            } else {
                Err(RenderError::Readback("no active surface target".into()))
            }
        }
        RenderTargetRef::Offscreen(rt_id) => {
            let info = store
                .targets
                .get(rt_id.index(), rt_id.generation())
                .ok_or_else(|| RenderError::Readback("offscreen target invalid".into()))?;
            store
                .textures
                .get(info.color_texture.index(), info.color_texture.generation())
                .map(|t| &t.view)
                .ok_or_else(|| RenderError::Readback("offscreen color texture missing".into()))
        }
    }
}

pub(crate) fn encode_pass(
    store: &WgpuStore,
    encoder: &mut wgpu::CommandEncoder,
    surface_view: Option<&wgpu::TextureView>,
    list: &CommandList,
    recorded: &RecordedPass,
) -> Result<(), RenderError> {
    let color_attachment = match recorded.desc.color {
        Some(color) => {
            let color_view = resolve_color_view(store, surface_view, color.target)?;
            let resolve_view = match color.resolve_target {
                Some(rt) => Some(resolve_color_view(store, surface_view, rt)?),
                None => None,
            };
            Some(wgpu::RenderPassColorAttachment {
                view: color_view,
                depth_slice: None,
                resolve_target: resolve_view,
                ops: wgpu::Operations {
                    load: conv::to_wgpu_load_color(color.load),
                    store: conv::to_wgpu_store(color.store),
                },
            })
        }
        None => None,
    };
    let color_slice = [color_attachment];
    let color_attachments: &[Option<wgpu::RenderPassColorAttachment<'_>>] =
        if recorded.desc.color.is_some() {
            &color_slice
        } else {
            &[]
        };
    let depth_stencil = recorded.desc.depth_stencil.and_then(|ds| {
        let tex = store
            .textures
            .get(ds.texture.index(), ds.texture.generation())?;
        Some(wgpu::RenderPassDepthStencilAttachment {
            view: &tex.view,
            depth_ops: ds
                .depth_load
                .zip(ds.depth_store)
                .map(|(load, store)| wgpu::Operations {
                    load: conv::to_wgpu_load_f32(load),
                    store: conv::to_wgpu_store(store),
                }),
            stencil_ops: ds.stencil_load.zip(ds.stencil_store).map(|(load, store)| {
                wgpu::Operations {
                    load: conv::to_wgpu_load_u32(load),
                    store: conv::to_wgpu_store(store),
                }
            }),
        })
    });
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(recorded.desc.label),
        color_attachments,
        depth_stencil_attachment: depth_stencil,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    for cmd in list.pass_cmds(recorded) {
        match *cmd {
            DrawCmd::SetViewport(r) => {
                pass.set_viewport(r.x, r.y, r.width, r.height, r.min_depth, r.max_depth);
            }
            DrawCmd::SetScissor(s) => pass.set_scissor_rect(s.x, s.y, s.width, s.height),
            DrawCmd::SetPipeline(id) => {
                if let Some(p) = store.pipelines.get(id.index(), id.generation()) {
                    pass.set_pipeline(p);
                }
            }
            DrawCmd::SetStencilReference(r) => pass.set_stencil_reference(r),
            DrawCmd::SetBindGroup {
                slot,
                group,
                ref dynamic_offsets,
                dynamic_offset_count,
            } => {
                if let Some(bg) = store.bind_groups.get(group.index(), group.generation()) {
                    pass.set_bind_group(
                        slot,
                        bg,
                        &dynamic_offsets[..dynamic_offset_count as usize],
                    );
                }
            }
            DrawCmd::SetVertexBuffer {
                slot,
                buffer,
                offset,
                size,
            } => {
                if let Some(buf) = store.buffers.get(buffer.index(), buffer.generation()) {
                    pass.set_vertex_buffer(slot, buf.slice(offset..offset + size));
                }
            }
            DrawCmd::SetIndexBuffer {
                buffer,
                offset,
                size,
                format,
            } => {
                if let Some(buf) = store.buffers.get(buffer.index(), buffer.generation()) {
                    pass.set_index_buffer(
                        buf.slice(offset..offset + size),
                        conv::to_wgpu_index_format(format),
                    );
                }
            }
            DrawCmd::Draw {
                vertices_start,
                vertices_end,
                instances_start,
                instances_end,
            } => pass.draw(vertices_start..vertices_end, instances_start..instances_end),
            DrawCmd::DrawIndexed {
                indices_start,
                indices_end,
                base_vertex,
                instances_start,
                instances_end,
            } => pass.draw_indexed(
                indices_start..indices_end,
                base_vertex,
                instances_start..instances_end,
            ),
        }
    }
    Ok(())
}

pub(crate) fn build_wgpu_pipeline(
    device: &wgpu::Device,
    desc: &PipelineDesc<'_>,
    layouts: &[wgpu::BindGroupLayout],
) -> wgpu::RenderPipeline {
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some(desc.label),
        source: wgpu::ShaderSource::Wgsl(desc.wgsl.into()),
    });
    let layout_refs: Vec<Option<&wgpu::BindGroupLayout>> = layouts.iter().map(Some).collect();
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some(desc.label),
        bind_group_layouts: &layout_refs,
        immediate_size: 0,
    });
    let attrs_per_buf: Vec<Vec<wgpu::VertexAttribute>> = desc
        .vertex_buffers
        .iter()
        .map(|vb| {
            vb.attributes
                .iter()
                .map(|a| wgpu::VertexAttribute {
                    offset: a.offset,
                    shader_location: a.shader_location,
                    format: conv::to_wgpu_vertex_format(a.format),
                })
                .collect()
        })
        .collect();
    let vb_layouts: Vec<Option<wgpu::VertexBufferLayout<'_>>> = desc
        .vertex_buffers
        .iter()
        .zip(attrs_per_buf.iter())
        .map(|(vb, attrs)| {
            Some(wgpu::VertexBufferLayout {
                array_stride: vb.array_stride,
                step_mode: conv::to_wgpu_step_mode(vb.step_mode),
                attributes: attrs,
            })
        })
        .collect();
    let targets = desc.color_format.map(|fmt| {
        [Some(wgpu::ColorTargetState {
            format: conv::to_wgpu_format(fmt),
            blend: desc.blend.map(conv::to_wgpu_blend),
            write_mask: conv::to_wgpu_color_writes(desc.color_write_mask),
        })]
    });
    let fragment = desc
        .fragment_entry
        .zip(targets.as_ref())
        .map(|(entry, targets)| wgpu::FragmentState {
            module: &module,
            entry_point: Some(entry),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            targets,
        });
    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some(desc.label),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &module,
            entry_point: Some(desc.vertex_entry),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            buffers: &vb_layouts,
        },
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            strip_index_format: None,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: conv::to_wgpu_cull(desc.cull_mode),
            unclipped_depth: false,
            polygon_mode: wgpu::PolygonMode::Fill,
            conservative: false,
        },
        depth_stencil: desc.depth_stencil.map(conv::to_wgpu_depth_stencil),
        multisample: wgpu::MultisampleState {
            count: desc.sample_count.max(1),
            ..Default::default()
        },
        fragment,
        multiview_mask: None,
        cache: None,
    })
}
