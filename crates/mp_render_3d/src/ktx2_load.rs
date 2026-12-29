//! Pure-Rust KTX2 container loader with opt-in `basis-transcode` support.
//!
//! Queries `backend.format_features(...)` (which respects enabled device
//! features) and falls back cleanly to `Rgba8UnormSrgb` when compressed formats
//! are unavailable.

use mp_render::{GpuBackend, TextureDesc, TextureFormat, TextureId, TextureUsage};

/// Loaded GPU texture metadata returned by [`load_ktx2_bytes`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoadedTexture3D {
    /// Identifier.
    pub id: TextureId,
    /// Format.
    pub format: TextureFormat,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
}

/// Parse and upload an uncompressed KTX2 v2 texture behind [`GpuBackend`].
pub fn load_ktx2_bytes(
    backend: &mut dyn GpuBackend,
    label: &str,
    bytes: &[u8],
) -> Result<LoadedTexture3D, String> {
    let reader = ktx2::Reader::new(bytes).map_err(|e| format!("invalid KTX2 container: {e:?}"))?;
    let header = reader.header();
    if let Some(scheme) = header.supercompression_scheme {
        return Err(format!(
            "unsupported KTX2 supercompression scheme {scheme:?}; transcode or decompress before uploading"
        ));
    }
    let width = header.pixel_width;
    let height = header.pixel_height;
    let max_dim = backend.limits().max_texture_dimension_2d;
    if width == 0 || height == 0 {
        return Err("KTX2 dimensions must be non-zero".to_owned());
    }
    if width > max_dim || height > max_dim {
        return Err(format!(
            "KTX2 dimensions {width}x{height} exceed device limit {max_dim}"
        ));
    }
    let format = match header.format {
        Some(ktx2::Format::R8G8B8A8_SRGB) => TextureFormat::Rgba8UnormSrgb,
        Some(ktx2::Format::R8G8B8A8_UNORM) => TextureFormat::Rgba8Unorm,
        Some(ktx2::Format::BC7_SRGB_BLOCK) => TextureFormat::Bc7RgbaUnormSrgb,
        Some(ktx2::Format::BC7_UNORM_BLOCK) => TextureFormat::Bc7RgbaUnorm,
        Some(ktx2::Format::ETC2_R8G8B8_SRGB_BLOCK) => TextureFormat::Etc2Rgb8UnormSrgb,
        Some(ktx2::Format::ETC2_R8G8B8_UNORM_BLOCK) => TextureFormat::Etc2Rgb8Unorm,
        Some(ktx2::Format::ASTC_4x4_SRGB_BLOCK) => TextureFormat::Astc4x4UnormSrgb,
        Some(ktx2::Format::ASTC_4x4_UNORM_BLOCK) => TextureFormat::Astc4x4Unorm,
        other => return Err(format!("unsupported KTX2 vkFormat: {other:?}")),
    };
    if format.is_compressed() && !backend.format_features(format).texture_binding {
        return Err(format!(
            "device does not support compressed KTX2 format {format:?}"
        ));
    }
    let level = reader
        .levels()
        .next()
        .ok_or_else(|| "KTX2 contains no mip levels".to_owned())?;
    let (bpr, rows) = if format.is_compressed() {
        let blocks_x = width.div_ceil(4);
        let blocks_y = height.div_ceil(4);
        let block_bytes = match format {
            TextureFormat::Etc2Rgb8Unorm | TextureFormat::Etc2Rgb8UnormSrgb => 8,
            _ => 16,
        };
        let bpr = blocks_x
            .checked_mul(block_bytes)
            .ok_or_else(|| "KTX2 bytes-per-row overflow".to_owned())?;
        (bpr, blocks_y)
    } else {
        let bpr = width
            .checked_mul(4)
            .ok_or_else(|| "KTX2 bytes-per-row overflow".to_owned())?;
        (bpr, height)
    };
    let expected = (bpr as usize)
        .checked_mul(rows as usize)
        .ok_or_else(|| "KTX2 mip byte size overflow".to_owned())?;
    if level.uncompressed_byte_length != level.data.len() as u64 || level.data.len() < expected {
        return Err(format!(
            "KTX2 mip 0 payload length {} does not match expected {expected} bytes",
            level.data.len()
        ));
    }
    let id = backend
        .create_texture(&TextureDesc {
            label,
            width,
            height,
            format,
            usage: TextureUsage::TEXTURE_BINDING | TextureUsage::COPY_DST,
            sample_count: 1,
        })
        .map_err(|e| e.to_string())?;
    if let Err(err) = backend.write_texture_mip(id, 0, width, height, bpr, level.data) {
        backend.destroy_texture(id);
        return Err(err.to_string());
    }
    Ok(LoadedTexture3D {
        id,
        format,
        width,
        height,
    })
}

/// Transcode a Basis Universal `.basis` or Basis-encoded `.ktx2` asset to the
/// best device-supported format (`Astc4x4` -> `Bc7` -> `Etc2` -> `Rgba8`).
#[cfg(feature = "basis-transcode")]
pub fn load_basis_bytes(
    backend: &mut dyn GpuBackend,
    label: &str,
    bytes: &[u8],
) -> Result<LoadedTexture3D, String> {
    use basisu::{TargetFormat, Transcoder};

    let transcoder = Transcoder::new(bytes).map_err(|e| format!("Basis parse failed: {e:?}"))?;
    let (width, height) = transcoder.base_dimensions();
    let max_dim = backend.limits().max_texture_dimension_2d;
    if width == 0 || height == 0 {
        return Err("Basis texture dimensions must be non-zero".to_owned());
    }
    if width > max_dim || height > max_dim {
        return Err(format!(
            "Basis texture dimensions {width}x{height} exceed device limit {max_dim}"
        ));
    }
    let (target, gpu_format, bpr) = if backend
        .format_features(TextureFormat::Astc4x4UnormSrgb)
        .texture_binding
        && transcoder.supports(TargetFormat::Astc4x4Rgba)
    {
        (
            TargetFormat::Astc4x4Rgba,
            TextureFormat::Astc4x4UnormSrgb,
            width
                .div_ceil(4)
                .checked_mul(16)
                .ok_or_else(|| "Basis bytes-per-row overflow".to_owned())?,
        )
    } else if backend
        .format_features(TextureFormat::Bc7RgbaUnormSrgb)
        .texture_binding
        && transcoder.supports(TargetFormat::Bc7Rgba)
    {
        (
            TargetFormat::Bc7Rgba,
            TextureFormat::Bc7RgbaUnormSrgb,
            width
                .div_ceil(4)
                .checked_mul(16)
                .ok_or_else(|| "Basis bytes-per-row overflow".to_owned())?,
        )
    } else {
        (
            TargetFormat::Rgba32,
            TextureFormat::Rgba8UnormSrgb,
            width
                .checked_mul(4)
                .ok_or_else(|| "Basis bytes-per-row overflow".to_owned())?,
        )
    };
    let decoded = transcoder
        .transcode(0, target, basisu::DecodeFlags::NONE)
        .map_err(|e| format!("Basis transcode failed: {e:?}"))?;
    let id = backend
        .create_texture(&TextureDesc {
            label,
            width,
            height,
            format: gpu_format,
            usage: TextureUsage::TEXTURE_BINDING | TextureUsage::COPY_DST,
            sample_count: 1,
        })
        .map_err(|e| e.to_string())?;
    if let Err(err) = backend.write_texture_mip(id, 0, width, height, bpr, &decoded) {
        backend.destroy_texture(id);
        return Err(err.to_string());
    }
    Ok(LoadedTexture3D {
        id,
        format: gpu_format,
        width,
        height,
    })
}
