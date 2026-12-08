//! Runtime atlas loading from `.atlas.json` + a raw `.rgba` image.
//!
//! Android never decodes a PNG. `mp bake atlas` converts an authored PNG into
//! tightly packed RGBA8 plus this JSON metadata, and the runtime only uploads
//! the raw bytes. The same metadata types (`mp_schema::assets::AtlasMeta`) are
//! used by the host-side validator, so the two sides cannot drift.

use std::path::Path;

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
    pub fn from_rgba8(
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
        let expected = width as usize * height as usize * 4;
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

        let texture = device.create_texture(&wgpu::TextureDescriptor {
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
        });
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

        Ok(Self {
            texture,
            view,
            sampler,
            width,
            height,
        })
    }

    /// A 1x1 white texture, used by the SDF mode which samples no atlas.
    pub fn white(device: &wgpu::Device, queue: &wgpu::Queue) -> Self {
        Self::from_rgba8(
            device,
            queue,
            1,
            1,
            &[255, 255, 255, 255],
            false,
            "mp-white",
        )
        .expect("1x1 white texture is always valid")
    }
}

/// A loaded atlas: metadata plus the uploaded texture.
pub struct Atlas {
    pub meta: AtlasMeta,
    pub texture: Texture2D,
}

impl Atlas {
    /// Load `<path>.atlas.json` and the raw image it names.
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
    pub fn from_raw(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        meta: AtlasMeta,
        bytes: &[u8],
    ) -> Result<Self, AssetError> {
        let texture = Texture2D::from_rgba8(
            device,
            queue,
            meta.width,
            meta.height,
            bytes,
            true,
            "mp-atlas",
        )?;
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
/// Exact frame edges would sample between the last texel of this frame and the
/// first texel of the neighbouring atlas entry under linear filtering. Insetting
/// by half a texel moves the sample onto texel centers, which removes the faint
/// seam above a nine-slice panel without changing the frame rectangle.
pub fn frame_uv(meta: &AtlasMeta, name: &str) -> Option<[f32; 4]> {
    let frame = meta.frames.get(name)?;
    let width = meta.width.max(1) as f32;
    let height = meta.height.max(1) as f32;
    let inset_x = 0.5f32.min(frame.w as f32 * 0.5);
    let inset_y = 0.5f32.min(frame.h as f32 * 0.5);
    Some([
        (frame.x as f32 + inset_x) / width,
        (frame.y as f32 + inset_y) / height,
        (frame.x as f32 + frame.w as f32 - inset_x) / width,
        (frame.y as f32 + frame.h as f32 - inset_y) / height,
    ])
}

/// Normalized nine-slice insets for a frame in `meta`.
pub fn nine_slice_insets(meta: &AtlasMeta, name: &str, border: [f32; 4]) -> Option<[f32; 4]> {
    let frame = meta.frames.get(name)?;
    let width = frame.w.max(1) as f32;
    let height = frame.h.max(1) as f32;
    Some([
        (border[0] / width).clamp(0.0, 1.0),
        (border[1] / height).clamp(0.0, 1.0),
        (border[2] / width).clamp(0.0, 1.0),
        (border[3] / height).clamp(0.0, 1.0),
    ])
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn meta() -> AtlasMeta {
        let mut frames = BTreeMap::new();
        frames.insert(
            "button".to_owned(),
            AtlasFrame {
                x: 10,
                y: 20,
                w: 100,
                h: 50,
            },
        );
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
        let meta = meta();
        let uv = frame_uv(&meta, "button").unwrap();
        assert!((uv[0] - 0.0525).abs() < 1e-6);
        assert!((uv[1] - 0.205).abs() < 1e-6);
        assert!((uv[2] - 0.5475).abs() < 1e-6);
        assert!((uv[3] - 0.695).abs() < 1e-6);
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
}
