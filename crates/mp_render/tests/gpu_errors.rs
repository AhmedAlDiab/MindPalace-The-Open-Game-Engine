//! Headless coverage for the shared first-error GPU validation latch.

use std::sync::{Mutex, MutexGuard};

static LOCK: Mutex<()> = Mutex::new(());

fn lock() -> MutexGuard<'static, ()> {
    LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn headless_gpu() -> mp_render::GpuContext {
    let instance =
        wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    mp_render::GpuContext::request(&instance, None).unwrap()
}

#[test]
fn error_latch_is_first_wins_and_take_clears() {
    let _guard = lock();
    let _ = mp_render::take_gpu_error();
    let gpu = headless_gpu();
    let oversized = gpu.device.limits().max_buffer_size.saturating_add(1);
    let first = mp_render::capture_validation(&gpu.device, "first invalid", || {
        gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("invalid-one"),
            size: oversized,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::VERTEX,
            mapped_at_creation: false,
        })
    });
    drop(first);
    let second = mp_render::capture_validation(&gpu.device, "second invalid", || {
        gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("invalid-two"),
            size: oversized,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::VERTEX,
            mapped_at_creation: false,
        })
    });
    drop(second);

    let latched = mp_render::first_gpu_error().expect("first validation error latched");
    assert!(latched.contains("first invalid"), "{latched}");
    assert!(!latched.contains("second invalid"), "{latched}");
    assert_eq!(mp_render::take_gpu_error(), Some(latched));
    assert_eq!(mp_render::take_gpu_error(), None);
}

#[test]
fn capture_validation_returns_value_and_leaves_clean_latch() {
    let _guard = lock();
    let _ = mp_render::take_gpu_error();
    let gpu = headless_gpu();
    let buffer = mp_render::capture_validation(&gpu.device, "valid buffer", || {
        gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("valid-buffer"),
            size: 64,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::VERTEX,
            mapped_at_creation: false,
        })
    });
    assert_eq!(buffer.size(), 64);
    assert!(mp_render::take_gpu_error().is_none());
}

#[test]
fn color_reexport_matches_mp_core() {
    let _guard = lock();
    let _ = mp_render::take_gpu_error();
    let color: mp_render::Color = mp_core::Color::BLACK;
    assert_eq!(color, mp_core::Color::BLACK);
    assert_eq!(mp_render::to_wgpu_color(mp_render::Color::WHITE).a, 1.0);
}

#[test]
fn scoped_gpu_errors_are_isolated_and_first_wins() {
    let scope_a = 10_001;
    let scope_b = 10_002;
    let _ = mp_render::take_gpu_error_for(scope_a);
    let _ = mp_render::take_gpu_error_for(scope_b);
    mp_render::store_gpu_error_for(scope_a, "first-a".to_owned());
    mp_render::store_gpu_error_for(scope_a, "second-a".to_owned());
    mp_render::store_gpu_error_for(scope_b, "first-b".to_owned());
    assert_eq!(
        mp_render::take_gpu_error_for(scope_a).as_deref(),
        Some("first-a")
    );
    assert_eq!(mp_render::take_gpu_error_for(scope_a), None);
    assert_eq!(
        mp_render::take_gpu_error_for(scope_b).as_deref(),
        Some("first-b")
    );
    assert_eq!(mp_render::take_gpu_error_for(scope_b), None);
}
