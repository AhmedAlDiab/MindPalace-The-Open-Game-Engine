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
