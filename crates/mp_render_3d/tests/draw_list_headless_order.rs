//! GPU-free `HeadlessRecorderBackend` trace tests for Phase 1 multi-draw:
//! shadow pass ordering, per-cascade viewport/scissor, `Opaque -> AlphaMask ->
//! Transparent` pass ordering, depth sorting, instanced append offsets across
//! multi-camera single submission, MSAA resolve, and zero handle leaks.

use mp_render::{
    Color, CommandList, GpuBackend, HeadlessRecorderBackend, LoadOp, RecordedDrawKind,
    RenderTargetRef, TextureFormat,
};
use mp_render_3d::{
    Camera3D, DepthOps3D, DirectionalLight3D, DrawItem3D, DrawList3D, InstanceData3D, LightRig3D,
    MaterialDesc3D, ObjectUniform, PassKind3D, Pipeline3DConfig, Renderer3D,
};

fn model_at(x: f32, y: f32, z: f32) -> [[f32; 4]; 4] {
    [
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
        [x, y, z, 1.0],
    ]
}

#[test]
fn shadow_pass_precedes_sorted_opaque_mask_transparent_and_multi_camera_instances() {
    let mut backend = HeadlessRecorderBackend::new();
    let cfg = Pipeline3DConfig {
        sample_count: 4,
        ..Default::default()
    };
    let mut r = Renderer3D::with_config(&mut backend, TextureFormat::Rgba8UnormSrgb, cfg).unwrap();
    let mat_opaque = r
        .create_material(
            &mut backend,
            MaterialDesc3D {
                pass: PassKind3D::Opaque,
                ..Default::default()
            },
        )
        .unwrap();
    let mat_mask = r
        .create_material(
            &mut backend,
            MaterialDesc3D {
                pass: PassKind3D::AlphaMask,
                alpha_cutoff: 0.5,
                ..Default::default()
            },
        )
        .unwrap();
    let mat_trans = r
        .create_material(
            &mut backend,
            MaterialDesc3D {
                pass: PassKind3D::Transparent,
                cast_shadows: false,
                ..Default::default()
            },
        )
        .unwrap();

    let mesh = r.mesh().slice();
    let cam = Camera3D::new([0.0, 2.0, 10.0], [0.0; 3], [0.0, 1.0, 0.0], 0.9, 0.1, 100.0);
    let dir_light = DirectionalLight3D::default();
    let rig = LightRig3D::new();

    let mut list = DrawList3D::new();
    // Push intentionally out of order: transparent near, transparent far, mask, opaque.
    list.push(DrawItem3D {
        mesh,
        material: mat_trans,
        object: ObjectUniform::new(model_at(0.0, 0.0, 5.0), [1.0, 0.0, 0.0, 0.5], 16.0, 0.0),
        cast_shadows: false,
        depth_override: None,
    });
    list.push(DrawItem3D {
        mesh,
        material: mat_trans,
        object: ObjectUniform::new(model_at(0.0, 0.0, -5.0), [0.0, 0.0, 1.0, 0.5], 16.0, 0.0),
        cast_shadows: false,
        depth_override: None,
    });
    list.push(DrawItem3D {
        mesh,
        material: mat_mask,
        object: ObjectUniform::new(model_at(1.0, 0.0, 0.0), [0.0, 1.0, 0.0, 1.0], 16.0, 0.0),
        cast_shadows: true,
        depth_override: None,
    });
    list.push(DrawItem3D {
        mesh,
        material: mat_opaque,
        object: ObjectUniform::new(model_at(-1.0, 0.0, 0.0), [1.0, 1.0, 1.0, 1.0], 16.0, 0.0),
        cast_shadows: true,
        depth_override: None,
    });
    let instances = [
        InstanceData3D::new(model_at(-2.0, 0.0, 0.0), [1.0, 0.0, 0.0, 1.0]),
        InstanceData3D::new(model_at(2.0, 0.0, 0.0), [0.0, 0.0, 1.0, 1.0]),
        InstanceData3D::new(model_at(0.0, 2.0, 0.0), [0.0, 1.0, 0.0, 1.0]),
    ];
    list.push_instanced(mesh, mat_opaque, &instances, [0.0; 3], true);

    let mut cmd = CommandList::new();
    r.begin_frame();
    // Submit two cameras in ONE CommandList to verify append cursors never overlap.
    r.draw_list_lit(
        &mut backend,
        &mut cmd,
        RenderTargetRef::Surface,
        128,
        128,
        &cam,
        &dir_light,
        &rig,
        &mut list,
        LoadOp::Clear(Color::BLACK),
        DepthOps3D::CLEAR_DISCARD,
    );
    let cam2 = Camera3D::new([3.0, 3.0, 10.0], [0.0; 3], [0.0, 1.0, 0.0], 0.9, 0.1, 100.0);
    r.draw_list_lit(
        &mut backend,
        &mut cmd,
        RenderTargetRef::Surface,
        128,
        128,
        &cam2,
        &dir_light,
        &rig,
        &mut list,
        LoadOp::Clear(Color::BLACK),
        DepthOps3D::CLEAR_DISCARD,
    );

    backend.submit(&cmd).unwrap();
    let frame = backend.last_frame().unwrap();
    // shadow1, main1, shadow2, main2
    assert_eq!(frame.passes.len(), 4);
    assert_eq!(frame.passes[0].label, "mp-3d-csm-shadow-pass");
    assert_eq!(frame.passes[0].target, None);
    assert!(frame.passes[0].depth_stencil.is_some());
    assert_eq!(frame.passes[0].color_load, None);
    assert_eq!(
        frame.passes[0].depth_stencil.unwrap().depth_load,
        Some(LoadOp::Clear(1.0))
    );
    // Last cascade tile (index 2 -> col 0, row 1) must have exact scissor/viewport.
    let tile = dir_light.csm.cascade_resolution;
    assert_eq!(frame.passes[0].scissor.unwrap().y, tile);
    assert_eq!(frame.passes[0].viewport.unwrap().width, tile as f32);

    // Main pass resolves 4x MSAA directly to surface.
    let main1 = &frame.passes[1];
    assert_eq!(main1.label, "mp-3d-draw-list-pass");
    assert_eq!(main1.resolve_target, Some(RenderTargetRef::Surface));
    assert_eq!(main1.draws.len(), 5);
    // Verify opaque instanced draw has instances 0..3.
    let inst1 = main1
        .draws
        .iter()
        .find(|d| matches!(d.kind, RecordedDrawKind::DrawIndexed { ref instances, .. } if instances.end == 3))
        .expect("instanced draw in cam1");
    let main2 = &frame.passes[3];
    let inst2 = main2
        .draws
        .iter()
        .find(|d| matches!(d.kind, RecordedDrawKind::DrawIndexed { ref instances, .. } if instances.end == 3))
        .expect("instanced draw in cam2");
    // Camera 2's instance buffer offset MUST be strictly after Camera 1's!
    let (_, off1, len1) = inst1.vertex_buffers[1].unwrap();
    let (_, off2, _) = inst2.vertex_buffers[1].unwrap();
    assert!(
        off2 >= off1 + len1,
        "off2={off2} must not overlap off1={off1}+{len1}"
    );

    // Transparent draws must be sorted back-to-front (far item 1 has larger ring offset than near item 0).
    let trans_draws: Vec<_> = main1.draws[main1.draws.len() - 2..].iter().collect();
    assert_eq!(trans_draws.len(), 2);
    let dyn_first = trans_draws[0].bind_groups[1].unwrap().dynamic_offsets[0];
    let dyn_second = trans_draws[1].bind_groups[1].unwrap().dynamic_offsets[0];
    assert!(
        dyn_first > dyn_second,
        "far transparent draw (item 1, off={dyn_first}) must precede near (item 0, off={dyn_second})"
    );

    r.destroy(&mut backend);
    assert_eq!(backend.live_buffers(), 0);
    assert_eq!(backend.live_textures(), 0);
    assert_eq!(backend.live_samplers(), 0);
    assert_eq!(backend.live_bind_group_layouts(), 0);
    assert_eq!(backend.live_bind_groups(), 0);
    assert_eq!(backend.live_pipelines(), 0);
    assert_eq!(backend.live_render_targets(), 0);
}

#[test]
fn format_rebuild_preserves_materials_and_generates_stale_ids() {
    let mut backend = HeadlessRecorderBackend::new();
    let mut r = Renderer3D::new(&mut backend, TextureFormat::Rgba8UnormSrgb).unwrap();
    let m1 = r
        .create_material(&mut backend, MaterialDesc3D::default())
        .unwrap();
    let m2 = r
        .create_material(&mut backend, MaterialDesc3D::default())
        .unwrap();
    r.destroy_material(&mut backend, m1);
    let m1_reused = r
        .create_material(&mut backend, MaterialDesc3D::default())
        .unwrap();
    assert_ne!(m1, m1_reused);
    assert!(
        r.update_material(&mut backend, m1, MaterialDesc3D::default())
            .is_err()
    );
    r.rebuild_for_format(&mut backend, TextureFormat::Bgra8UnormSrgb)
        .unwrap();
    assert!(
        r.update_material(&mut backend, m2, MaterialDesc3D::default())
            .is_ok()
    );
    assert!(
        r.update_material(&mut backend, m1_reused, MaterialDesc3D::default())
            .is_ok()
    );
    r.destroy(&mut backend);
}

#[test]
fn csm_counts_truncated_casters_and_shares_instance_upload() {
    let mut backend = HeadlessRecorderBackend::new();
    let mut r = Renderer3D::new(&mut backend, TextureFormat::Rgba8UnormSrgb).unwrap();
    let mat = r
        .create_material(&mut backend, MaterialDesc3D::default())
        .unwrap();
    let mesh = r.mesh().slice();
    let mut list = DrawList3D::new();
    // 2 non-shadow-casters must not consume caster slots.
    for _ in 0..2 {
        list.push(DrawItem3D {
            mesh,
            material: mat,
            object: ObjectUniform::new(model_at(0.0, 0.0, 0.0), [1.0; 4], 16.0, 0.0),
            cast_shadows: false,
            depth_override: None,
        });
    }
    // 66 shadow casters -> 2 truncated beyond MAX_SINGLE_SHADOW_CASTERS (64).
    for i in 0..66 {
        list.push(DrawItem3D {
            mesh,
            material: mat,
            object: ObjectUniform::new(model_at(i as f32 * 0.1, 0.0, 0.0), [1.0; 4], 16.0, 0.0),
            cast_shadows: true,
            depth_override: None,
        });
    }
    let inst = [
        InstanceData3D::new(model_at(0.0, 1.0, 0.0), [1.0; 4]),
        InstanceData3D::new(model_at(1.0, 1.0, 0.0), [1.0; 4]),
    ];
    list.push_instanced(mesh, mat, &inst, [0.0; 3], true);
    let mut cmd = CommandList::new();
    r.begin_frame();
    r.draw_list_lit(
        &mut backend,
        &mut cmd,
        RenderTargetRef::Surface,
        128,
        128,
        &Camera3D::new([0.0, 2.0, 10.0], [0.0; 3], [0.0, 1.0, 0.0], 0.9, 0.1, 100.0),
        &DirectionalLight3D::default(),
        &LightRig3D::new(),
        &mut list,
        LoadOp::Clear(Color::BLACK),
        DepthOps3D::CLEAR_DISCARD,
    );
    assert_eq!(r.last_truncated_shadow_casters(), 2);
    backend.submit(&cmd).unwrap();
    let frame = backend.last_frame().unwrap();
    let shadow_inst = frame.passes[0]
        .draws
        .iter()
        .find(|d| matches!(d.kind, RecordedDrawKind::DrawIndexed { ref instances, .. } if instances.end == 2))
        .unwrap()
        .vertex_buffers[1]
        .unwrap();
    let main_inst = frame.passes[1]
        .draws
        .iter()
        .find(|d| matches!(d.kind, RecordedDrawKind::DrawIndexed { ref instances, .. } if instances.end == 2))
        .unwrap()
        .vertex_buffers[1]
        .unwrap();
    assert_eq!(shadow_inst, main_inst);
    r.destroy(&mut backend);
}
