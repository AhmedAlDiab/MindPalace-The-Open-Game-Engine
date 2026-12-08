use std::alloc::{GlobalAlloc, Layout, System};
use std::sync::atomic::{AtomicUsize, Ordering};

use mp_render_3d::{Camera3D, DirectionalLight, ObjectUniform, SceneUniform, rotation_y};

struct Counting;
static BYTES: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        BYTES.fetch_add(layout.size(), Ordering::SeqCst);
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
    let before = BYTES.load(Ordering::SeqCst);
    for frame in 0..1000 {
        let model = rotation_y(frame as f32 * 0.015);
        let scene = SceneUniform::new(&camera, 0.45, &light);
        let object = ObjectUniform::new(model, [0.8, 0.5, 0.2, 1.0], 32.0, 0.5);
        sink += scene.view_proj[0][0] + object.model[0][0];
    }
    let after = BYTES.load(Ordering::SeqCst);
    assert!(sink.is_finite());
    assert_eq!(after - before, 0, "3D frame math must not allocate");
}
