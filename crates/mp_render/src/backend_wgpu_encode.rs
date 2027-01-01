//! Command-list pass encoding and pipeline construction for [`WgpuBackend`].

use crate::RenderError;
use crate::backend_wgpu::WgpuStore;
use crate::backend_wgpu_convert as conv;
use crate::command_list::{CommandList, DrawCmd, RecordedPass};
use crate::handles::{RenderTargetId, RenderTargetRef};
use crate::types::{PipelineDesc, TextureFormat};

fn resolve_color_view<'a>(
    store: &'a WgpuStore,
    surface_view: Option<(&'a wgpu::TextureView, TextureFormat)>,
    capture_surface_target: Option<RenderTargetId>,
    target: RenderTargetRef,
) -> Result<(&'a wgpu::TextureView, TextureFormat), RenderError> {
    match target {
        RenderTargetRef::Surface => {
            if let Some((view, format)) = surface_view {
                Ok((view, format))
            } else if let Some(rt_id) = capture_surface_target.or(store.surface_target) {
                let entry = store
                    .targets
                    .get(rt_id.arena(), rt_id.index(), rt_id.generation())
                    .ok_or_else(|| RenderError::Readback("surface target destroyed".into()))?;
                let ct = entry.info.color_texture;
                store
                    .textures
                    .get(ct.arena(), ct.index(), ct.generation())
                    .map(|t| (&t.view, entry.info.color_format))
                    .ok_or_else(|| RenderError::Readback("surface color texture missing".into()))
            } else {
                Err(RenderError::Readback("no active surface target".into()))
            }
        }
        RenderTargetRef::Offscreen(rt_id) => {
            let entry = store
                .targets
                .get(rt_id.arena(), rt_id.index(), rt_id.generation())
                .ok_or_else(|| RenderError::Readback("offscreen target invalid".into()))?;
            let ct = entry.info.color_texture;
            store
                .textures
                .get(ct.arena(), ct.index(), ct.generation())
                .map(|t| (&t.view, entry.info.color_format))
                .ok_or_else(|| RenderError::Readback("offscreen color texture missing".into()))
        }
    }
}

pub(crate) fn encode_pass(
    store: &WgpuStore,
    encoder: &mut wgpu::CommandEncoder,
    surface_view: Option<(&wgpu::TextureView, TextureFormat)>,
    capture_surface_target: Option<RenderTargetId>,
    list: &CommandList,
    pass_index: usize,
    recorded: &RecordedPass,
) -> Result<(), RenderError> {
    let color_attachment = match recorded.desc.color {
        Some(color) => {
            let (color_view, color_format) =
                resolve_color_view(store, surface_view, capture_surface_target, color.target)?;
            let resolve_view = match color.resolve_target {
                Some(rt) => {
                    Some(resolve_color_view(store, surface_view, capture_surface_target, rt)?.0)
                }
                None => None,
            };
            Some(wgpu::RenderPassColorAttachment {
                view: color_view,
                depth_slice: None,
                resolve_target: resolve_view,
                ops: wgpu::Operations {
                    load: conv::to_wgpu_load_color_for_format(color.load, color_format),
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
    let depth_stencil = match recorded.desc.depth_stencil {
        Some(ds) => {
            let tex = store
                .textures
                .get(
                    ds.texture.arena(),
                    ds.texture.index(),
                    ds.texture.generation(),
                )
                .ok_or_else(|| {
                    RenderError::Readback("invalid depth stencil texture handle".into())
                })?;
            Some(wgpu::RenderPassDepthStencilAttachment {
                view: &tex.view,
                depth_ops: ds.depth_load.zip(ds.depth_store).map(|(load, store)| {
                    wgpu::Operations {
                        load: conv::to_wgpu_load_f32(load),
                        store: conv::to_wgpu_store(store),
                    }
                }),
                stencil_ops: ds.stencil_load.zip(ds.stencil_store).map(|(load, store)| {
                    wgpu::Operations {
                        load: conv::to_wgpu_load_u32(load),
                        store: conv::to_wgpu_store(store),
                    }
                }),
            })
        }
        None => None,
    };
    let (vp_override, sc_override) = list.pass_override(pass_index);
    let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(recorded.desc.label),
        color_attachments,
        depth_stencil_attachment: depth_stencil,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    if let Some(r) = vp_override {
        pass.set_viewport(r.x, r.y, r.width, r.height, r.min_depth, r.max_depth);
    }
    if let Some(s) = sc_override {
        pass.set_scissor_rect(s.x, s.y, s.width, s.height);
    }
    for cmd in list.pass_cmds(recorded) {
        match *cmd {
            DrawCmd::SetViewport(r) => {
                if vp_override.is_none() {
                    pass.set_viewport(r.x, r.y, r.width, r.height, r.min_depth, r.max_depth);
                }
            }
            DrawCmd::SetScissor(s) => {
                if sc_override.is_none() {
                    pass.set_scissor_rect(s.x, s.y, s.width, s.height);
                }
            }
            DrawCmd::SetPipeline(id) => {
                let p = store
                    .pipelines
                    .get(id.arena(), id.index(), id.generation())
                    .ok_or_else(|| RenderError::Readback("invalid pipeline handle".into()))?;
                pass.set_pipeline(p);
            }
            DrawCmd::SetStencilReference(r) => pass.set_stencil_reference(r),
            DrawCmd::SetBindGroup {
                slot,
                group,
                ref dynamic_offsets,
                dynamic_offset_count,
            } => {
                let bg = store
                    .bind_groups
                    .get(group.arena(), group.index(), group.generation())
                    .ok_or_else(|| RenderError::Readback("invalid bind group handle".into()))?;
                pass.set_bind_group(slot, bg, &dynamic_offsets[..dynamic_offset_count as usize]);
            }
            DrawCmd::SetVertexBuffer {
                slot,
                buffer,
                offset,
                size,
            } => {
                let buf = store
                    .buffers
                    .get(buffer.arena(), buffer.index(), buffer.generation())
                    .ok_or_else(|| RenderError::Readback("invalid vertex buffer handle".into()))?;
                let end = offset
                    .checked_add(size)
                    .filter(|&e| e <= buf.size())
                    .ok_or_else(|| {
                        RenderError::Readback("vertex buffer slice out of bounds".into())
                    })?;
                pass.set_vertex_buffer(slot, buf.slice(offset..end));
            }
            DrawCmd::SetIndexBuffer {
                buffer,
                offset,
                size,
                format,
            } => {
                let buf = store
                    .buffers
                    .get(buffer.arena(), buffer.index(), buffer.generation())
                    .ok_or_else(|| RenderError::Readback("invalid index buffer handle".into()))?;
                let end = offset
                    .checked_add(size)
                    .filter(|&e| e <= buf.size())
                    .ok_or_else(|| {
                        RenderError::Readback("index buffer slice out of bounds".into())
                    })?;
                pass.set_index_buffer(buf.slice(offset..end), conv::to_wgpu_index_format(format));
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
