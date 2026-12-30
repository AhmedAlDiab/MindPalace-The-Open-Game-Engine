//! Runtime atlas loading from `.atlas.json` + a raw `.rgba` image.
//!
//! Android never decodes a PNG. `mp bake atlas` converts an authored PNG into
//! tightly packed RGBA8 plus this JSON metadata, and the runtime only uploads
//! the raw bytes. The same metadata types (`mp_schema::assets::AtlasMeta`) are
//! used by the host-side validator, so the two sides cannot drift.

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
use std::path::Path;

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
use mp_platform::{AssetSource, normalize_asset_path};
use mp_schema::assets::{AtlasFrame, AtlasMeta};

use mp_render::{
    AddressMode, AsyncGpuBackend, FilterMode, GpuBackend, SamplerDesc, SamplerId, TextureDesc,
    TextureFormat, TextureId, TextureUsage,
};

use crate::error::AssetError;

/// A GPU texture handle plus its sampler handle.
pub struct Texture2D {
    /// Identifier.
    pub id: TextureId,
    /// Sampler.
    pub sampler: SamplerId,
    /// Width.
    pub width: u32,
    /// Height.
    pub height: u32,
}

impl Texture2D {
    /// Upload tightly packed RGBA8 pixels with linear filtering.
    ///
    /// `srgb` is true for colour art and false for data textures such as MSDF
    /// distance fields, where the stored bytes are not colours.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn from_rgba8(
        backend: &mut impl AsyncGpuBackend,
        width: u32,
        height: u32,
        rgba: &[u8],
        srgb: bool,
        label: &str,
    ) -> Result<Self, AssetError> {
        Self::from_rgba8_with_filter(
            backend,
            width,
            height,
            rgba,
            srgb,
            FilterMode::Linear,
            label,
        )
    }

    /// Upload tightly packed RGBA8 pixels with an explicit [`FilterMode`].
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    #[allow(clippy::too_many_arguments)]
    pub fn from_rgba8_with_filter(
        backend: &mut impl AsyncGpuBackend,
        width: u32,
        height: u32,
        rgba: &[u8],
        srgb: bool,
        filter: FilterMode,
        label: &str,
    ) -> Result<Self, AssetError> {
        pollster::block_on(Self::from_rgba8_with_filter_async(
            backend, width, height, rgba, srgb, filter, label,
        ))
    }

    /// Upload tightly packed RGBA8 with linear filtering and await validation.
    pub async fn from_rgba8_async(
        backend: &mut impl AsyncGpuBackend,
        width: u32,
        height: u32,
        rgba: &[u8],
        srgb: bool,
        label: &str,
    ) -> Result<Self, AssetError> {
        Self::from_rgba8_with_filter_async(
            backend,
            width,
            height,
            rgba,
            srgb,
            FilterMode::Linear,
            label,
        )
        .await
    }

    /// Upload tightly packed RGBA8 with an explicit [`FilterMode`] and await validation.
    #[allow(clippy::too_many_arguments)]
    pub async fn from_rgba8_with_filter_async(
        backend: &mut impl AsyncGpuBackend,
        width: u32,
        height: u32,
        rgba: &[u8],
        srgb: bool,
        filter: FilterMode,
        label: &str,
    ) -> Result<Self, AssetError> {
        if width == 0 || height == 0 || width > 16_384 || height > 16_384 {
            return Err(AssetError::Dimensions(format!(
                "{label}: dimensions {width}x{height} are outside 1..=16384"
            )));
        }
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| AssetError::Dimensions("RGBA length overflow".into()))?;
        if rgba.len() != expected {
            return Err(AssetError::Dimensions(format!(
                "{label}: {} bytes, expected {expected} for {width}x{height} RGBA8",
                rgba.len()
            )));
        }

        let format = if srgb {
            TextureFormat::Rgba8UnormSrgb
        } else {
            TextureFormat::Rgba8Unorm
        };
        let id = backend
            .create_texture_checked_async(
                &TextureDesc {
                    label,
                    width,
                    height,
                    format,
                    usage: TextureUsage::TEXTURE_BINDING | TextureUsage::COPY_DST,
                    sample_count: 1,
                },
                Some(rgba),
            )
            .await
            .map_err(|e| AssetError::Texture(e.to_string()))?;
        let sampler = backend
            .create_sampler(&SamplerDesc {
                label: "mp-texture-sampler",
                address_u: AddressMode::ClampToEdge,
                address_v: AddressMode::ClampToEdge,
                mag_filter: filter,
                min_filter: filter,
                compare: None,
            })
            .map_err(|e| {
                backend.destroy_texture(id);
                AssetError::Texture(e.to_string())
            })?;
        Ok(Self {
            id,
            sampler,
            width,
            height,
        })
    }

    /// Release GPU resources associated with this texture.
    pub fn destroy(self, backend: &mut dyn GpuBackend) {
        backend.destroy_texture(self.id);
        backend.destroy_sampler(self.sampler);
    }

    /// A 1x1 white texture, used by the SDF mode which samples no atlas.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn white(backend: &mut impl AsyncGpuBackend) -> Result<Self, AssetError> {
        pollster::block_on(Self::white_async(backend))
    }

    /// Upload the white texture reserved for untextured quads.
    pub async fn white_async(backend: &mut impl AsyncGpuBackend) -> Result<Self, AssetError> {
        Self::from_rgba8_async(backend, 1, 1, &[255, 255, 255, 255], false, "mp-white").await
    }

    /// Synchronous 1x1 white texture upload for native object-safe `&mut dyn GpuBackend` callers.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn white_sync(backend: &mut dyn GpuBackend) -> Result<Self, AssetError> {
        let rgba: &[u8] = &[255, 255, 255, 255];
        let id = backend
            .create_texture(&TextureDesc {
                label: "mp-white",
                width: 1,
                height: 1,
                format: TextureFormat::Rgba8Unorm,
                usage: TextureUsage::TEXTURE_BINDING | TextureUsage::COPY_DST,
                sample_count: 1,
            })
            .map_err(|e| AssetError::Texture(e.to_string()))?;
        if let Err(error) = backend.write_texture(id, 1, 1, rgba) {
            backend.destroy_texture(id);
            return Err(AssetError::Texture(error.to_string()));
        }
        let sampler = backend
            .create_sampler(&SamplerDesc {
                label: "mp-texture-sampler",
                address_u: AddressMode::ClampToEdge,
                address_v: AddressMode::ClampToEdge,
                mag_filter: FilterMode::Linear,
                min_filter: FilterMode::Linear,
                compare: None,
            })
            .map_err(|e| {
                backend.destroy_texture(id);
                AssetError::Texture(e.to_string())
            })?;
        Ok(Self {
            id,
            sampler,
            width: 1,
            height: 1,
        })
    }
}

/// A loaded atlas: metadata plus the uploaded texture.
pub struct Atlas {
    /// Meta.
    pub meta: AtlasMeta,
    /// Texture.
    pub texture: Texture2D,
}

impl Atlas {
    /// Load `<path>.atlas.json` and the raw image it names.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn load(
        backend: &mut impl AsyncGpuBackend,
        path: impl AsRef<Path>,
    ) -> Result<Self, AssetError> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path).map_err(|error| {
            AssetError::Io(format!("could not read {}: {error}", path.display()))
        })?;
        let meta: AtlasMeta = serde_json::from_str(&text)
            .map_err(|error| AssetError::Json(format!("{}: {error}", path.display())))?;
        let base = path.parent().unwrap_or_else(|| Path::new("."));
        Self::from_meta(backend, meta, base)
    }

    /// Load an atlas and its raw texture through an [`AssetSource`].
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn load_from_source(
        backend: &mut impl AsyncGpuBackend,
        source: &dyn AssetSource,
        path: impl AsRef<Path>,
    ) -> Result<Self, AssetError> {
        let path = path.as_ref();
        let text = source.read_string(path).map_err(|error| {
            AssetError::Io(format!("could not read {}: {error}", path.display()))
        })?;
        let meta: AtlasMeta = serde_json::from_str(&text)
            .map_err(|error| AssetError::Json(format!("{}: {error}", path.display())))?;
        let base = path.parent().unwrap_or_else(|| Path::new("."));
        let image_path = normalize_asset_path(base, &meta.image);
        let bytes = source.read_bytes(&image_path).map_err(|error| {
            AssetError::Io(format!("could not read {}: {error}", image_path.display()))
        })?;
        Self::from_raw(backend, meta, &bytes)
    }

    /// Build an atlas from already-parsed metadata and a directory containing the raw image.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn from_meta(
        backend: &mut impl AsyncGpuBackend,
        meta: AtlasMeta,
        base: &Path,
    ) -> Result<Self, AssetError> {
        let image_path = base.join(&meta.image);
        let bytes = std::fs::read(&image_path).map_err(|error| {
            AssetError::Io(format!("could not read {}: {error}", image_path.display()))
        })?;
        Self::from_raw(backend, meta, &bytes)
    }

    /// Build an atlas from metadata plus in-memory raw RGBA8 bytes.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn from_raw(
        backend: &mut impl AsyncGpuBackend,
        meta: AtlasMeta,
        bytes: &[u8],
    ) -> Result<Self, AssetError> {
        pollster::block_on(Self::from_raw_async(backend, meta, bytes))
    }

    /// Build an atlas from decoded metadata and in-memory RGBA8 pixels.
    pub async fn from_raw_async(
        backend: &mut impl AsyncGpuBackend,
        meta: AtlasMeta,
        bytes: &[u8],
    ) -> Result<Self, AssetError> {
        let filter = match meta.filter {
            mp_schema::assets::AtlasFilter::Linear => FilterMode::Linear,
            mp_schema::assets::AtlasFilter::Nearest => FilterMode::Nearest,
        };
        let texture = Texture2D::from_rgba8_with_filter_async(
            backend,
            meta.width,
            meta.height,
            bytes,
            true,
            filter,
            "mp-atlas",
        )
        .await?;
        Ok(Self { meta, texture })
    }

    /// Frame.
    pub fn frame(&self, name: &str) -> Option<&AtlasFrame> {
        self.meta.frames.get(name)
    }

    /// Normalized UV rectangle `[u0, v0, u1, v1]` for a named frame.
    pub fn frame_uv(&self, name: &str) -> Option<[f32; 4]> {
        frame_uv(&self.meta, name)
    }

    /// Size in source pixels.
    pub fn frame_size(&self, name: &str) -> Option<[f32; 2]> {
        let frame = self.frame(name)?;
        Some([frame.w as f32, frame.h as f32])
    }

    /// Normalized insets inside a frame, for [`crate::QuadInstance::nine_slice`].
    ///
    /// `border` is `[left, top, right, bottom]` in source pixels.
    pub fn nine_slice_insets(&self, name: &str, border: [f32; 4]) -> Option<[f32; 4]> {
        nine_slice_insets(&self.meta, name, border)
    }
}

/// Normalized UV rectangle for a frame in `meta`.
///
/// Normalized `[u0, v0, u1, v1]` for `name` using exact frame edges, matching
/// [`crate::font::glyph_uv`].
///
/// GPU fragment centers on 1:1 quads already sample texel centers; linear-
/// filtered upscaling relies on the atlas baker's edge-extrusion gutter
/// (`extrude >= 1`) rather than cropping half a texel off each frame edge.
pub fn frame_uv(meta: &AtlasMeta, name: &str) -> Option<[f32; 4]> {
    let frame = meta.frames.get(name)?;
    let width = meta.width.max(1) as f32;
    let height = meta.height.max(1) as f32;
    Some([
        frame.x as f32 / width,
        frame.y as f32 / height,
        (frame.x as f32 + frame.w as f32) / width,
        (frame.y as f32 + frame.h as f32) / height,
    ])
}

/// Normalized nine-slice insets for a frame in `meta`.
///
/// Each side is divided by the frame extent and clamped to `0..=1`. Opposite
/// sides are then clamped **as a pair**: independent clamping lets
/// `left + right` reach `2.0`, and the shader would then draw a middle band with
/// negative width (inverted, flickering edges). Scaling the pair keeps their
/// ratio and guarantees the centre band stays non-negative.
pub fn nine_slice_insets(meta: &AtlasMeta, name: &str, border: [f32; 4]) -> Option<[f32; 4]> {
    let frame = meta.frames.get(name)?;
    let width = frame.w.max(1) as f32;
    let height = frame.h.max(1) as f32;
    let horizontal = clamp_pair(
        (border[0] / width).clamp(0.0, 1.0),
        (border[2] / width).clamp(0.0, 1.0),
    );
    let vertical = clamp_pair(
        (border[1] / height).clamp(0.0, 1.0),
        (border[3] / height).clamp(0.0, 1.0),
    );
    Some([horizontal.0, vertical.0, horizontal.1, vertical.1])
}

/// Shrink a near/far pair so their sum never exceeds `1.0`.
fn clamp_pair(near: f32, far: f32) -> (f32, f32) {
    let sum = near + far;
    if sum > 1.0 {
        (near / sum, far / sum)
    } else {
        (near, far)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn meta() -> AtlasMeta {
        let mut frames = BTreeMap::new();
        frames.insert("button".to_owned(), AtlasFrame::new(10, 20, 100, 50));
        AtlasMeta {
            version: 1,
            image: "ui.rgba".to_owned(),
            width: 200,
            height: 100,
            filter: Default::default(),
            frames,
        }
    }

    #[test]
    fn frame_uv_is_normalized() {
        let mut meta = meta();
        meta.frames
            .insert("pixel".to_owned(), AtlasFrame::new(0, 0, 1, 1));
        let uv = frame_uv(&meta, "button").unwrap();
        assert!((uv[0] - 0.05).abs() < 1e-6);
        assert!((uv[1] - 0.2).abs() < 1e-6);
        assert!((uv[2] - 0.55).abs() < 1e-6);
        assert!((uv[3] - 0.7).abs() < 1e-6);
        let pixel = frame_uv(&meta, "pixel").unwrap();
        assert!(pixel[2] > pixel[0] && pixel[3] > pixel[1]);
        assert!(frame_uv(&meta, "missing").is_none());
    }

    #[test]
    fn nine_slice_insets_are_normalized_to_the_frame() {
        let meta = meta();
        let insets = nine_slice_insets(&meta, "button", [10.0, 5.0, 20.0, 25.0]).unwrap();
        assert!((insets[0] - 0.1).abs() < 1e-6);
        assert!((insets[1] - 0.1).abs() < 1e-6);
        assert!((insets[2] - 0.2).abs() < 1e-6);
        assert!((insets[3] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn nine_slice_insets_never_leave_a_negative_middle_band() {
        let meta = meta();
        // 100x50 frame: 80 + 80 px of horizontal border is 1.6 after independent
        // clamping, which would invert the centre band.
        let insets = nine_slice_insets(&meta, "button", [80.0, 5.0, 80.0, 45.0]).unwrap();
        assert!(
            (insets[0] + insets[2] - 1.0).abs() < 1e-6,
            "horizontal pair must fill exactly 1.0, got {insets:?}"
        );
        assert!(
            (insets[1] + insets[3] - 1.0).abs() < 1e-6,
            "vertical pair must fill exactly 1.0, got {insets:?}"
        );
        // The pair keeps its authored ratio (80:80 horizontal, 5:45 vertical).
        assert!((insets[0] - 0.5).abs() < 1e-6);
        assert!((insets[1] - 0.1).abs() < 1e-6);
    }
}
