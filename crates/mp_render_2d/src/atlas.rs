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

use crate::error::AssetError;

/// A GPU texture plus its sampler.
pub struct Texture2D {
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
    pub sampler: wgpu::Sampler,
    pub width: u32,
    pub height: u32,
}

impl Texture2D {
    /// Upload tightly packed RGBA8 pixels.
    ///
    /// `srgb` is true for colour art and false for data textures such as MSDF
    /// distance fields, where the stored bytes are not colours.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn from_rgba8(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
        rgba: &[u8],
        srgb: bool,
        label: &str,
    ) -> Result<Self, AssetError> {
        pollster::block_on(Self::from_rgba8_async(
            device, queue, width, height, rgba, srgb, label,
        ))
    }

    /// Upload tightly packed RGBA8 and await validation of the full upload.
    pub async fn from_rgba8_async(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        width: u32,
        height: u32,
        rgba: &[u8],
        srgb: bool,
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
            wgpu::TextureFormat::Rgba8UnormSrgb
        } else {
            wgpu::TextureFormat::Rgba8Unorm
        };

        let texture = mp_render::create_texture_checked_async(
            device,
            &wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
                texture_binding_view_dimension: None,
            },
        )
        .await
        .map_err(AssetError::Texture)?;
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );

        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("mp-texture-sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Nearest,
            ..Default::default()
        });

        let pending = scope.pop();
        if let Some(error) = pending.await {
            return Err(AssetError::Texture(error.to_string()));
        }
        Ok(Self {
            texture,
            view,
            sampler,
            width,
            height,
        })
    }

    /// A 1x1 white texture, used by the SDF mode which samples no atlas.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn white(device: &wgpu::Device, queue: &wgpu::Queue) -> Result<Self, AssetError> {
        pollster::block_on(Self::white_async(device, queue))
    }

    /// Upload the white texture reserved for untextured quads.
    pub async fn white_async(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
    ) -> Result<Self, AssetError> {
        Self::from_rgba8_async(
            device,
            queue,
            1,
            1,
            &[255, 255, 255, 255],
            false,
            "mp-white",
        )
        .await
    }
}

/// A loaded atlas: metadata plus the uploaded texture.
pub struct Atlas {
    pub meta: AtlasMeta,
    pub texture: Texture2D,
}

impl Atlas {
    /// Load `<path>.atlas.json` and the raw image it names.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn load(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        path: impl AsRef<Path>,
    ) -> Result<Self, AssetError> {
        let path = path.as_ref();
        let text = std::fs::read_to_string(path).map_err(|error| {
            AssetError::Io(format!("could not read {}: {error}", path.display()))
        })?;
        let meta: AtlasMeta = serde_json::from_str(&text)
            .map_err(|error| AssetError::Json(format!("{}: {error}", path.display())))?;
        let base = path.parent().unwrap_or_else(|| Path::new("."));
        Self::from_meta(device, queue, meta, base)
    }

    /// Load an atlas and its raw texture through an [`AssetSource`].
    ///
    /// This is the Android-compatible path: no filesystem API is required and
    /// no PNG decoder is involved. The metadata path may be scene-relative.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn load_from_source(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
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
        Self::from_raw(device, queue, meta, &bytes)
    }

    /// Build an atlas from already-parsed metadata and a directory that
    /// contains the raw image.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn from_meta(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        meta: AtlasMeta,
        base: &Path,
    ) -> Result<Self, AssetError> {
        let image_path = base.join(&meta.image);
        let bytes = std::fs::read(&image_path).map_err(|error| {
            AssetError::Io(format!("could not read {}: {error}", image_path.display()))
        })?;
        Self::from_raw(device, queue, meta, &bytes)
    }

    /// Build an atlas from metadata plus in-memory raw RGBA8 bytes.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn from_raw(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        meta: AtlasMeta,
        bytes: &[u8],
    ) -> Result<Self, AssetError> {
        pollster::block_on(Self::from_raw_async(device, queue, meta, bytes))
    }

    /// Build an atlas from decoded metadata and in-memory RGBA8 pixels.
    pub async fn from_raw_async(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        meta: AtlasMeta,
        bytes: &[u8],
    ) -> Result<Self, AssetError> {
        let texture = Texture2D::from_rgba8_async(
            device,
            queue,
            meta.width,
            meta.height,
            bytes,
            true,
            "mp-atlas",
        )
        .await?;
        Ok(Self { meta, texture })
    }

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
