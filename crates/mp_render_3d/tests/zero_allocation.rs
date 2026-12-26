use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use mp_render::{
    Color, CommandList, HeadlessRecorderBackend, LoadOp, RenderTargetRef, TextureFormat,
};
use mp_render_3d::{Camera3D, DirectionalLight, ObjectUniform, SceneUniform, rotation_y};

thread_local! {
    static BYTES: Cell<usize> = const { Cell::new(0) };
}

struct Counting;

// SAFETY: layouts and pointers are forwarded unchanged to System. The default
// alloc_zeroed and realloc both call alloc once with the full requested size.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = BYTES.try_with(|n| n.set(n.get().wrapping_add(layout.size())));
        unsafe { System.alloc(layout) }
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) }
    }
}

#[global_allocator]
static ALLOC: Counting = Counting;

#[test]
fn warmed_frame_math_allocates_nothing() {
    let camera = Camera3D::default();
    let light = DirectionalLight::default();
    let mut sink = 0.0_f32;
    // Warm up.
    let _ = SceneUniform::new(&camera, 0.45, &light);
    BYTES.with(|_| {});
    let before = BYTES.get();
    for frame in 0..1000 {
        let model = rotation_y(frame as f32 * 0.015);
        let scene = SceneUniform::new(&camera, 0.45, &light);
        let object = ObjectUniform::new(model, [0.8, 0.5, 0.2, 1.0], 32.0, 0.5);
        sink += scene.view_proj[0][0] + object.model[0][0];
    }
    let after = BYTES.get();
    assert!(sink.is_finite());
    assert_eq!(after - before, 0, "3D frame math must not allocate");

    let mut h = mp_render_2d::HeadlessRenderer::new(8, 8).unwrap();
    let format = TextureFormat::Rgba8UnormSrgb;
    let mut renderer = mp_render_3d::Renderer3D::new(h.backend_mut(), format).unwrap();
    renderer.ensure_depth(h.backend_mut(), 8, 8).unwrap();
    let before = BYTES.get();
    for _ in 0..1000 {
        renderer.ensure_depth(h.backend_mut(), 8, 8).unwrap();
        renderer
            .rebuild_for_format(h.backend_mut(), format)
            .unwrap();
    }
    assert_eq!(
        BYTES.get() - before,
        0,
        "warmed depth and matching format checks must not allocate"
    );
    renderer.destroy(h.backend_mut());
}

#[test]
fn warmed_draw_frame_command_recording_allocates_nothing() {
    let mut backend = HeadlessRecorderBackend::new();
    let format = TextureFormat::Rgba8UnormSrgb;
    let mut renderer = mp_render_3d::Renderer3D::new(&mut backend, format).unwrap();
    let mut cmd = CommandList::new();
    // Warm up depth, command list, and upload buffers.
    for _ in 0..4 {
        cmd.reset();
        renderer.begin_frame();
        renderer.draw_frame(
            &mut backend,
            &mut cmd,
            RenderTargetRef::Surface,
            64,
            64,
            LoadOp::Clear(Color::BLACK),
        );
    }
    BYTES.with(|_| {});
    let before = BYTES.get();
    for _ in 0..500 {
        cmd.reset();
        renderer.begin_frame();
        renderer.draw_frame(
            &mut backend,
            &mut cmd,
            RenderTargetRef::Surface,
            64,
            64,
            LoadOp::Clear(Color::BLACK),
        );
    }
    let after = BYTES.get();
    assert_eq!(
        after - before,
        0,
        "warmed Renderer3D command recording must not allocate"
    );
    renderer.destroy(&mut backend);
}

#[test]
fn warmed_draw_list_command_recording_allocates_nothing() {
    use mp_render_3d::{DepthOps3D, DrawItem3D, DrawList3D, InstanceData3D, MaterialDesc3D};

    let mut backend = HeadlessRecorderBackend::new();
    let format = TextureFormat::Rgba8UnormSrgb;
    let mut renderer = mp_render_3d::Renderer3D::new(&mut backend, format).unwrap();
    let mat = renderer
        .create_material(&mut backend, MaterialDesc3D::default())
        .unwrap();
    let mesh = renderer.mesh().slice();
    let camera = Camera3D::default();
    let light = DirectionalLight::default();
    let instances = [
        InstanceData3D::new(rotation_y(0.1), [1.0, 0.2, 0.2, 1.0]),
        InstanceData3D::new(rotation_y(0.5), [0.2, 1.0, 0.2, 1.0]),
    ];
    let mut list = DrawList3D::with_capacity(8, 4, 8);
    let mut cmd = CommandList::with_capacity(16_384, 32, 8, 128);

    // Warm up depth, pipelines, uniform rings, instance buffer, and command list.
    for _ in 0..4 {
        cmd.reset();
        list.clear();
        list.push(DrawItem3D {
            mesh,
            material: mat,
            object: ObjectUniform::new(rotation_y(0.2), [1.0; 4], 32.0, 0.5),
            cast_shadows: true,
            depth_override: None,
        });
        list.push_instanced(mesh, mat, &instances, [0.0; 3], true);
        renderer.begin_frame();
        renderer.draw_list(
            &mut backend,
            &mut cmd,
            RenderTargetRef::Surface,
            64,
            64,
            &camera,
            &light,
            &mut list,
            LoadOp::Clear(Color::BLACK),
            DepthOps3D::CLEAR_DISCARD,
        );
    }

    BYTES.with(|_| {});
    let before = BYTES.get();
    for frame in 0..500 {
        cmd.reset();
        list.clear();
        list.push(DrawItem3D {
            mesh,
            material: mat,
            object: ObjectUniform::new(rotation_y(frame as f32 * 0.01), [1.0; 4], 32.0, 0.5),
            cast_shadows: true,
            depth_override: None,
        });
        list.push_instanced(mesh, mat, &instances, [0.0; 3], true);
        renderer.begin_frame();
        renderer.draw_list(
            &mut backend,
            &mut cmd,
            RenderTargetRef::Surface,
            64,
            64,
            &camera,
            &light,
            &mut list,
            LoadOp::Clear(Color::BLACK),
            DepthOps3D::CLEAR_DISCARD,
        );
    }
    let after = BYTES.get();
    assert_eq!(
        after - before,
        0,
        "warmed DrawList3D + instanced recording must not allocate"
    );
    renderer.destroy(&mut backend);
}

#[test]
fn warmed_csm_and_lighting_draw_list_lit_allocates_nothing() {
    use mp_render_3d::{
        DepthOps3D, DirectionalLight3D, DrawItem3D, DrawList3D, InstanceData3D, LightRig3D,
        MaterialDesc3D, PointLight3D, SpotLight3D, compute_cascades,
    };

    let mut backend = HeadlessRecorderBackend::new();
    let format = TextureFormat::Rgba8UnormSrgb;
    let mut renderer = mp_render_3d::Renderer3D::new(&mut backend, format).unwrap();
    let mat = renderer
        .create_material(&mut backend, MaterialDesc3D::default())
        .unwrap();
    let mesh = renderer.mesh().slice();
    let camera = Camera3D::default();
    let dir_light = DirectionalLight3D::default();
    let mut rig = LightRig3D::new();
    rig.push_point(PointLight3D {
        position: [1.0, 2.0, 3.0],
        range: 8.0,
        color: [1.0, 0.5, 0.2],
        intensity: 1.5,
    });
    rig.push_spot(SpotLight3D {
        position: [-1.0, 3.0, 0.0],
        direction: [0.0, -1.0, 0.0],
        range: 10.0,
        color: [0.3, 0.8, 1.0],
        intensity: 2.0,
        inner_cone_rad: 0.2,
        outer_cone_rad: 0.5,
    });
    let instances = [
        InstanceData3D::new(rotation_y(0.1), [1.0, 0.2, 0.2, 1.0]),
        InstanceData3D::new(rotation_y(0.5), [0.2, 1.0, 0.2, 1.0]),
    ];
    let mut list = DrawList3D::with_capacity(8, 4, 8);
    let mut cmd = CommandList::with_capacity(32_768, 64, 8, 256);

    for _ in 0..4 {
        cmd.reset();
        list.clear();
        list.push(DrawItem3D {
            mesh,
            material: mat,
            object: ObjectUniform::new(rotation_y(0.2), [1.0; 4], 32.0, 0.5),
            cast_shadows: true,
            depth_override: None,
        });
        list.push_instanced(mesh, mat, &instances, [0.0; 3], true);
        renderer.begin_frame();
        renderer.draw_list_lit(
            &mut backend,
            &mut cmd,
            RenderTargetRef::Surface,
            64,
            64,
            &camera,
            &dir_light,
            &rig,
            &mut list,
            LoadOp::Clear(Color::BLACK),
            DepthOps3D::CLEAR_DISCARD,
        );
    }

    BYTES.with(|_| {});
    let before = BYTES.get();
    for frame in 0..250 {
        let c = compute_cascades(&camera, 1.0, dir_light.direction, &dir_light.csm);
        std::hint::black_box(c.splits[0]);
        cmd.reset();
        list.clear();
        list.push(DrawItem3D {
            mesh,
            material: mat,
            object: ObjectUniform::new(rotation_y(frame as f32 * 0.01), [1.0; 4], 32.0, 0.5),
            cast_shadows: true,
            depth_override: None,
        });
        list.push_instanced(mesh, mat, &instances, [0.0; 3], true);
        renderer.begin_frame();
        renderer.draw_list_lit(
            &mut backend,
            &mut cmd,
            RenderTargetRef::Surface,
            64,
            64,
            &camera,
            &dir_light,
            &rig,
            &mut list,
            LoadOp::Clear(Color::BLACK),
            DepthOps3D::CLEAR_DISCARD,
        );
    }
    let after = BYTES.get();
    assert_eq!(
        after - before,
        0,
        "warmed CSM + LightRig3D + draw_list_lit recording must not allocate"
    );
    renderer.destroy(&mut backend);
}
