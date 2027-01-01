//! Explicit runtime metadata loading, using the scene's contained asset source.
use crate::{AtlasAsset, BuildError, FontAsset, GameApp, read_json, resolve_reference};
use mp_schema::assets::AtlasMeta;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Maximum byte size permitted by [`GameApp::load_data_bytes`].
pub const MAX_DATA_BYTES: usize = mp_platform::assets::MAX_DATA_ASSET_BYTES;

/// Between retirements, every positive id below `next` is occupied.
#[derive(Clone, Debug)]
pub(crate) struct TextureSlotAllocator {
    next: u32,
    generation: u64,
    occupied: BTreeMap<u32, u64>,
}

impl TextureSlotAllocator {
    pub(crate) const fn new() -> Self {
        Self {
            next: 1,
            generation: 0,
            occupied: BTreeMap::new(),
        }
    }

    pub(crate) fn allocate(&mut self) -> Result<u32, BuildError> {
        let mut slot = self.next;
        loop {
            let next = slot
                .checked_add(1)
                .ok_or_else(|| BuildError::Asset("texture slot ids exhausted".into()))?;
            if !self.occupied.contains_key(&slot) {
                self.next = next;
                return Ok(self.refresh(slot));
            }
            slot = next;
        }
    }

    // Changing even a surviving active texture invalidates its cached pixels.
    pub(super) fn refresh(&mut self, slot: u32) -> u32 {
        self.generation = self.generation.wrapping_add(1);
        self.occupied.insert(slot, self.generation);
        slot
    }
}

/// One committed CPU texture description. A generation is local to this app;
/// it survives a push but changes on active reload and numeric slot reuse.
pub struct TextureUpload<'a> {
    /// Slot.
    pub slot: u32,
    /// Generation.
    pub generation: u64,
    /// Whether frozen is enabled.
    pub frozen: bool,
    source: &'a dyn mp_platform::AssetSource,
    image: &'a Path,
    width: u32,
    height: u32,
    srgb: bool,
    filter: mp_render::FilterMode,
}

impl TextureUpload<'_> {
    /// Read only the resolved RGBA image, never newer metadata than the UVs.
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn load(
        &self,
        backend: &mut impl mp_render::AsyncGpuBackend,
    ) -> Result<mp_render_2d::Texture2D, String> {
        let bytes = self.read_image()?;
        mp_render_2d::Texture2D::from_rgba8_with_filter(
            backend,
            self.width,
            self.height,
            &bytes,
            self.srgb,
            self.filter,
            self.label(),
        )
        .map_err(|error| format!("{}: {error}", self.image.display()))
    }

    /// Read and validate an upload using the committed image and color space.
    pub async fn load_async(
        &self,
        backend: &mut impl mp_render::AsyncGpuBackend,
    ) -> Result<mp_render_2d::Texture2D, String> {
        let bytes = self.read_image()?;
        mp_render_2d::Texture2D::from_rgba8_with_filter_async(
            backend,
            self.width,
            self.height,
            &bytes,
            self.srgb,
            self.filter,
            self.label(),
        )
        .await
        .map_err(|error| format!("{}: {error}", self.image.display()))
    }

    fn read_image(&self) -> Result<Vec<u8>, String> {
        self.source
            .read_bytes(self.image)
            .map_err(|error| format!("could not read {}: {error}", self.image.display()))
    }

    fn label(&self) -> &'static str {
        if self.srgb {
            "mp-atlas"
        } else {
            "mp-msdf-font"
        }
    }
}

pub(super) fn asset_slots<'a>(
    atlases: &'a BTreeMap<String, AtlasAsset>,
    fonts: &'a BTreeMap<String, FontAsset>,
) -> impl Iterator<Item = u32> + 'a {
    atlases
        .values()
        .map(|asset| asset.texture_slot_id)
        .chain(fonts.values().map(|asset| asset.texture_slot_id))
}

pub(super) fn check_active_reference(reference: &str) -> Result<(), BuildError> {
    if reference.starts_with("@background/") {
        return Err(BuildError::Asset(
            "reserved background texture alias".into(),
        ));
    }
    Ok(())
}

pub(super) fn background_assets<T: Clone>(assets: &BTreeMap<String, T>) -> BTreeMap<String, T> {
    assets
        .iter()
        .filter(|(key, _)| key.starts_with("@background/"))
        .map(|(key, asset)| (key.clone(), asset.clone()))
        .collect()
}

// A paused scene can have the same original reference as the active one.
pub(super) fn active_first<T>(assets: &BTreeMap<String, T>) -> impl Iterator<Item = &T> {
    let entries = assets.iter();
    entries
        .clone()
        .filter(|(key, _)| !key.starts_with("@background/"))
        .chain(entries.filter(|(key, _)| key.starts_with("@background/")))
        .map(|(_, asset)| asset)
}

impl GameApp {
    /// Enumerate active and frozen images using the metadata that produced the quads.
    pub fn texture_uploads(&self) -> impl Iterator<Item = TextureUpload<'_>> {
        let atlases = self.atlases.iter().map(|(key, a)| {
            let filter = match a.meta.filter {
                mp_schema::assets::AtlasFilter::Linear => mp_render::FilterMode::Linear,
                mp_schema::assets::AtlasFilter::Nearest => mp_render::FilterMode::Nearest,
            };
            (
                key,
                a.texture_slot_id,
                &a.image_path,
                a.meta.width,
                a.meta.height,
                true,
                filter,
            )
        });
        let fonts = self.fonts.iter().map(|(key, f)| {
            (
                key,
                f.texture_slot_id,
                &f.image_path,
                f.meta.width,
                f.meta.height,
                false,
                mp_render::FilterMode::Linear,
            )
        });
        atlases
            .chain(fonts)
            .filter_map(move |(key, slot, image, width, height, srgb, filter)| {
                Some(TextureUpload {
                    slot,
                    generation: self.texture_slots.occupied[&slot],
                    frozen: key.starts_with("@background/"),
                    source: self.asset_source.as_deref()?,
                    image,
                    width,
                    height,
                    srgb,
                    filter,
                })
            })
    }

    /// Rebuild only at a committed retirement boundary, never on a warmed tick.
    pub(super) fn sync_live_texture_slots(&mut self) {
        let live: BTreeSet<_> = asset_slots(&self.atlases, &self.fonts)
            .chain(self.scene_manager.stacked_slots())
            .collect();
        self.texture_slots
            .occupied
            .retain(|slot, _| live.contains(slot));
        self.texture_slots.next = 1;
    }

    /// Particles.
    pub fn particles(&self) -> &crate::particles::ParticlePool {
        self.fx.particles()
    }
    /// Particles mut.
    pub fn particles_mut(&mut self) -> &mut crate::particles::ParticlePool {
        self.fx.particles_mut()
    }

    /// Load an atlas relative to the current scene; hosts upload it on the next frame.
    /// Existing references retain their slot and do not trigger another upload.
    pub fn load_atlas(&mut self, reference: &str) -> Result<u32, BuildError> {
        check_active_reference(reference)?;
        if let Some(asset) = self.atlases.get(reference) {
            return Ok(asset.texture_slot_id);
        }
        let source = self
            .asset_source
            .as_ref()
            .ok_or_else(|| BuildError::Asset("runtime loading requires an asset source".into()))?;
        let base = self.scene_path.parent().unwrap_or_else(|| Path::new("."));
        let meta_path = resolve_reference(&self.asset_root, base, reference)?;
        let meta: AtlasMeta = read_json(source.as_ref(), &meta_path)?;
        let image_path = resolve_reference(
            &self.asset_root,
            meta_path.parent().unwrap_or_else(|| Path::new(".")),
            &meta.image,
        )?;
        let texture_slot_id = self.texture_slots.allocate()?;
        self.atlases.insert(
            reference.to_owned(),
            AtlasAsset {
                reference: reference.to_owned(),
                meta_path,
                image_path,
                meta,
                texture_slot_id,
            },
        );
        self.scene_manager.assets_changed();
        Ok(texture_slot_id)
    }

    /// Load contained scene-relative MSDF metadata with a root-relative NotFound fallback.
    /// Already loaded raw or canonical references retain their slot and asset revision.
    pub fn load_font(&mut self, reference: &str) -> Result<u32, BuildError> {
        check_active_reference(reference)?;
        if let Some(asset) = self.fonts.get(reference).or_else(|| {
            self.fonts.iter().find_map(|(key, asset)| {
                (!key.starts_with("@background/")
                    && crate::font_access::font_matches(
                        &self.font_scene_dir,
                        reference,
                        &asset.meta_path,
                    ))
                .then_some(asset)
            })
        }) {
            return Ok(asset.texture_slot_id);
        }
        let source = self
            .asset_source
            .as_ref()
            .ok_or_else(|| BuildError::Asset("runtime loading requires an asset source".into()))?;
        let base = self.scene_path.parent().unwrap_or_else(|| Path::new("."));
        let (meta_path, meta) = crate::font_access::resolve_font_metadata(
            &self.asset_root,
            base,
            reference,
            source.as_ref(),
        )?;
        if let Some((_, asset)) = self
            .fonts
            .iter()
            .find(|(key, asset)| !key.starts_with("@background/") && asset.meta_path == meta_path)
        {
            return Ok(asset.texture_slot_id);
        }
        let image_path = resolve_reference(
            &self.asset_root,
            meta_path.parent().unwrap_or_else(|| Path::new(".")),
            &meta.image,
        )?;
        let texture_slot_id = self.texture_slots.allocate()?;
        self.fonts.insert(
            reference.to_owned(),
            FontAsset {
                reference: reference.to_owned(),
                meta_path,
                image_path,
                meta,
                texture_slot_id,
            },
        );
        self.scene_manager.assets_changed();
        Ok(texture_slot_id)
    }

    /// Read raw gameplay data bytes (binary or UTF-8 JSON) relative to the current
    /// scene through the contained asset source, capped at [`MAX_DATA_BYTES`].
    pub fn load_data_bytes(&self, reference: &str) -> Result<Vec<u8>, BuildError> {
        self.load_data_bytes_capped(reference, MAX_DATA_BYTES)
    }

    /// Return the pixel dimensions `[width, height]` of `frame` inside a loaded atlas.
    pub fn atlas_frame_size(&self, asset_ref: &str, frame: &str) -> Option<[f32; 2]> {
        self.atlases
            .get(asset_ref)
            .and_then(|atlas| atlas.meta.frames.get(frame))
            .map(|f| [f.w as f32, f.h as f32])
    }

    /// Read raw gameplay data bytes relative to the current scene with an explicit
    /// upper bound clamped to [`MAX_DATA_BYTES`].
    pub fn load_data_bytes_capped(
        &self,
        reference: &str,
        max_bytes: usize,
    ) -> Result<Vec<u8>, BuildError> {
        if reference.is_empty() {
            return Err(BuildError::Asset("data asset reference is empty".into()));
        }
        let source = self.asset_source.as_ref().ok_or_else(|| {
            BuildError::Asset("loading data bytes requires an asset source".into())
        })?;
        let base = self.scene_path.parent().unwrap_or_else(|| Path::new("."));
        let resolved = resolve_reference(&self.asset_root, base, reference)?;
        let cap = max_bytes.min(MAX_DATA_BYTES);
        source
            .read_bytes_limited(&resolved, cap)
            .map_err(|error| BuildError::Asset(format!("{}: {error}", resolved.display())))
    }
}

#[cfg(test)]
#[test]
fn exhausted_allocator_does_not_wrap_or_commit_a_partial_scan() {
    let mut slots = TextureSlotAllocator::new();
    slots.next = u32::MAX - 1;
    slots.refresh(slots.next);
    assert!(slots.allocate().is_err());
    assert_eq!(slots.next, u32::MAX - 1);
    assert_eq!(slots.occupied, BTreeMap::from([(u32::MAX - 1, 1)]));
}

#[cfg(test)]
#[test]
fn atlas_frame_size_returns_loaded_frame_dimensions() {
    use mp_schema::assets::{AtlasFilter, AtlasFrame};
    let scene: mp_schema::Scene =
        serde_json::from_str(r#"{"name":"atlas","canvas":{"width":640,"height":480}}"#).unwrap();
    let mut app = GameApp::from_scene(scene, 1).unwrap();
    let mut frames = BTreeMap::new();
    frames.insert(
        "hero".to_owned(),
        AtlasFrame {
            x: 0,
            y: 0,
            w: 48,
            h: 64,
            source_w: Some(48),
            source_h: Some(64),
            trim_x: Some(0),
            trim_y: Some(0),
        },
    );
    app.atlases.insert(
        "sprites.atlas.json".to_owned(),
        AtlasAsset {
            reference: "sprites.atlas.json".to_owned(),
            meta_path: Path::new("sprites.atlas.json").to_path_buf(),
            image_path: Path::new("sprites.png").to_path_buf(),
            meta: AtlasMeta {
                version: 1,
                image: "sprites.png".to_owned(),
                width: 96,
                height: 128,
                filter: AtlasFilter::Nearest,
                frames,
            },
            texture_slot_id: 1,
        },
    );
    assert_eq!(
        app.atlas_frame_size("sprites.atlas.json", "hero"),
        Some([48.0, 64.0])
    );
    assert_eq!(app.atlas_frame_size("sprites.atlas.json", "missing"), None);
    assert_eq!(app.atlas_frame_size("missing.atlas.json", "hero"), None);
}
