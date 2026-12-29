//! Unit tests for `ColorWriteMask` bit mapping and non-RGBA8 `write_texture` stride checks.

use super::to_wgpu_color_writes;
use crate::types::{ColorWriteMask, TextureDesc, TextureFormat, TextureUsage};
use crate::{GpuBackend, WgpuBackend};

#[test]
fn color_write_mask_maps_each_channel_bit_exactly() {
    assert_eq!(
        to_wgpu_color_writes(ColorWriteMask::EMPTY),
        wgpu::ColorWrites::empty()
    );
    assert_eq!(
        to_wgpu_color_writes(ColorWriteMask::RED),
        wgpu::ColorWrites::RED
    );
    assert_eq!(
        to_wgpu_color_writes(ColorWriteMask::GREEN),
        wgpu::ColorWrites::GREEN
    );
    assert_eq!(
        to_wgpu_color_writes(ColorWriteMask::BLUE),
        wgpu::ColorWrites::BLUE
    );
    assert_eq!(
        to_wgpu_color_writes(ColorWriteMask::ALPHA),
        wgpu::ColorWrites::ALPHA
    );
    assert_eq!(
        to_wgpu_color_writes(ColorWriteMask::RED | ColorWriteMask::ALPHA),
        wgpu::ColorWrites::RED | wgpu::ColorWrites::ALPHA
    );
    assert_eq!(
        to_wgpu_color_writes(ColorWriteMask::ALL),
        wgpu::ColorWrites::ALL
    );
}

#[test]
fn write_texture_validates_format_stride_and_rejects_mismatched_length() {
    let mut backend = match WgpuBackend::new_headless() {
        Ok(b) => b,
        Err(err) => {
            eprintln!("skipping headless wgpu test: {err}");
            return;
        }
    };
    let tex = backend
        .create_texture(&TextureDesc {
            label: "rgba16f-stride",
            width: 2,
            height: 2,
            format: TextureFormat::Rgba16Float,
            usage: TextureUsage::TEXTURE_BINDING | TextureUsage::COPY_DST,
            sample_count: 1,
        })
        .expect("create Rgba16Float texture");

    // 2x2 RGBA8 length (16 B) must be rejected for Rgba16Float (32 B).
    let wrong = vec![0u8; 2 * 2 * 4];
    assert!(backend.write_texture(tex, 2, 2, &wrong).is_err());

    // Exact 2x2 Rgba16Float length (32 B) must succeed.
    let exact = vec![0u8; 2 * 2 * 8];
    assert!(backend.write_texture(tex, 2, 2, &exact).is_ok());

    // Out-of-range mip level must be rejected cleanly.
    assert!(
        backend
            .write_texture_mip(tex, 1, 1, 1, 8, &exact[..8])
            .is_err()
    );

    backend.destroy_texture(tex);
}
