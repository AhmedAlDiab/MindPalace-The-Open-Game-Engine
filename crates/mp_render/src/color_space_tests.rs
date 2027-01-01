//! Unit and headless GPU parity tests for sRGB <-> linear color-space helpers.

use super::*;
use crate::{
    CommandList, GpuBackend, RenderTargetDesc, RenderTargetRef, WgpuBackend, choose_format,
    resolve_surface_view_format,
};

#[test]
fn srgb_linear_round_trip_at_boundaries_and_authored_hex() {
    for &byte in &[0u8, 0x36u8, 0x7Fu8, 0xFFu8] {
        let srgb = f32::from(byte) / 255.0;
        let lin = srgb_to_linear_channel(srgb);
        let back = linear_to_srgb_channel(lin);
        assert!(
            (srgb - back).abs() <= 1.0e-5,
            "byte {byte:#04x}: {srgb} -> {lin} -> {back}"
        );
        let back_u8 = (back.clamp(0.0, 1.0) * 255.0).round() as u8;
        assert_eq!(back_u8, byte, "byte {byte:#04x} round-trip mismatch");
    }

    for [r, g, b] in [
        [0x36u8, 0x33u8, 0x3Fu8], // #36333F
        [0xE8u8, 0xC1u8, 0x70u8], // #E8C170
        [0x1Bu8, 0x1Eu8, 0x2Bu8], // #1B1E2B
    ] {
        let authored = color_from_srgb_u8(r, g, b, 255);
        let lin = srgb_to_linear_rgba([authored.r, authored.g, authored.b, authored.a]);
        assert_eq!(display_srgb8_from_linear(lin), [r, g, b, 255]);
        let round = color_from_linear_rgba(lin);
        assert_eq!(round.to_srgb8(), [r, g, b, 255]);
    }
}

#[test]
fn clear_color_for_format_matches_display_bytes_across_srgb_and_unorm() {
    let cases = [
        [0x36u8, 0x33u8, 0x3Fu8, 0xFFu8],
        [0xE8u8, 0xC1u8, 0x70u8, 0xFFu8],
        [0x1Bu8, 0x1Eu8, 0x2Bu8, 0xFFu8],
    ];
    for expected in cases {
        let authored = color_from_srgb_u8(expected[0], expected[1], expected[2], expected[3]);
        let srgb_clear = clear_color_for_format(authored, TextureFormat::Rgba8UnormSrgb);
        let unorm_clear = clear_color_for_format(authored, TextureFormat::Rgba8Unorm);
        let bgra_unorm_clear = clear_color_for_format(authored, TextureFormat::Bgra8Unorm);
        let f16_clear = clear_color_for_format(authored, TextureFormat::Rgba16Float);

        assert_eq!(srgb_clear, f16_clear);
        assert_eq!(unorm_clear, bgra_unorm_clear);
        // Hardware encodes srgb_clear -> sRGB; unorm_clear is already sRGB.
        assert_eq!(display_srgb8_from_linear(srgb_clear), expected);
        let unorm_u8 = unorm_clear.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
        assert_eq!(unorm_u8, expected);

        let wgpu_srgb = to_wgpu_color_for_format(authored, TextureFormat::Rgba8UnormSrgb);
        let wgpu_unorm = to_wgpu_color_for_format(authored, TextureFormat::Rgba8Unorm);
        assert!((wgpu_srgb.r - f64::from(srgb_clear[0])).abs() < 1e-6);
        assert!((wgpu_unorm.r - f64::from(unorm_clear[0])).abs() < 1e-6);
    }
}

#[test]
fn surface_format_selection_prefers_srgb_and_falls_back_cleanly() {
    use wgpu::TextureFormat::*;
    let caps_mixed = wgpu::SurfaceCapabilities {
        formats: vec![Bgra8Unorm, Rgba8Unorm, Rgba8UnormSrgb],
        ..Default::default()
    };
    assert_eq!(choose_format(&caps_mixed, None), Some(Rgba8UnormSrgb));

    let caps_linear_only = wgpu::SurfaceCapabilities {
        formats: vec![Bgra8Unorm, Rgba8Unorm],
        ..Default::default()
    };
    assert_eq!(choose_format(&caps_linear_only, None), Some(Bgra8Unorm));

    let (vf, vfs) = resolve_surface_view_format(Bgra8Unorm, true);
    assert_eq!(vf, Bgra8UnormSrgb);
    assert_eq!(vfs, vec![Bgra8UnormSrgb]);

    let (vf, vfs) = resolve_surface_view_format(Rgba8Unorm, false);
    assert_eq!(vf, Rgba8Unorm);
    assert!(vfs.is_empty());
}

#[test]
fn render_manager_zero_size_resize_without_surface_is_safe() {
    let mut manager = crate::RenderManager::new();
    manager.resize(0, 0);
    manager.resize(0, 128);
    manager.resize(128, 0);
    assert!(!manager.has_surface());
}

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
#[test]
fn gpu_clear_matches_authored_srgb_bytes_on_srgb_and_unorm_targets() {
    let mut backend = match WgpuBackend::new_headless() {
        Ok(b) => b,
        Err(err) if std::env::var_os("MP_ALLOW_NO_GPU").is_some() => {
            eprintln!("SKIPPED GPU test (MP_ALLOW_NO_GPU set): {err}");
            return;
        }
        Err(err) => panic!("GPU adapter required for sRGB parity test: {err}"),
    };
    let srgb_rt = backend
        .create_render_target(&RenderTargetDesc {
            label: "parity-srgb",
            width: 2,
            height: 2,
            color_format: TextureFormat::Rgba8UnormSrgb,
            depth_format: None,
            sample_count: 1,
            readable_by_shader: false,
            copy_src: true,
        })
        .expect("srgb target");
    let unorm_rt = backend
        .create_render_target(&RenderTargetDesc {
            label: "parity-unorm",
            width: 2,
            height: 2,
            color_format: TextureFormat::Rgba8Unorm,
            depth_format: None,
            sample_count: 1,
            readable_by_shader: false,
            copy_src: true,
        })
        .expect("unorm target");

    let mut cmd = CommandList::new();
    for expected in [
        [0x36u8, 0x33u8, 0x3Fu8, 0xFFu8],
        [0xE8u8, 0xC1u8, 0x70u8, 0xFFu8],
        [0x1Bu8, 0x1Eu8, 0x2Bu8, 0xFFu8],
    ] {
        let authored = color_from_srgb_u8(expected[0], expected[1], expected[2], expected[3]);
        cmd.reset();
        cmd.clear_target(
            "srgb-clear",
            RenderTargetRef::Offscreen(srgb_rt.id),
            authored,
        );
        cmd.clear_target(
            "unorm-clear",
            RenderTargetRef::Offscreen(unorm_rt.id),
            authored,
        );
        backend.submit(&cmd).expect("submit");
        let srgb_px = backend
            .read_render_target_rgba(srgb_rt.id)
            .expect("read srgb");
        let unorm_px = backend
            .read_render_target_rgba(unorm_rt.id)
            .expect("read unorm");
        for ch in 0..4 {
            assert!(
                srgb_px[ch].abs_diff(expected[ch]) <= 1,
                "srgb ch {ch}: got {:?}, expected {expected:?}",
                &srgb_px[..4]
            );
            assert!(
                unorm_px[ch].abs_diff(expected[ch]) <= 1,
                "unorm ch {ch}: got {:?}, expected {expected:?}",
                &unorm_px[..4]
            );
            assert!(
                srgb_px[ch].abs_diff(unorm_px[ch]) <= 1,
                "parity ch {ch}: srgb={:?} unorm={:?}",
                &srgb_px[..4],
                &unorm_px[..4]
            );
        }
    }
    backend.destroy_render_target(unorm_rt.id);
    backend.destroy_render_target(srgb_rt.id);
}
