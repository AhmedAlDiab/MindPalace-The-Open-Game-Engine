//! Explicit runtime metadata loading, using the scene's contained asset source.
use crate::{AtlasAsset, BuildError, FontAsset, GameApp, read_json, resolve_reference};
use mp_schema::assets::{AtlasMeta, MsdfFontMeta};
use std::path::Path;

/// Maximum byte size permitted by [`GameApp::load_data_bytes`].
pub const MAX_DATA_BYTES: usize = mp_platform::assets::MAX_DATA_ASSET_BYTES;

/// Monotonic texture slot allocator shared across initial load, hot reload,
/// runtime loading, and scene pushes/swaps so retired slot IDs are never reused.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TextureSlotAllocator {
    next: u32,
}

impl TextureSlotAllocator {
    pub(crate) const fn new() -> Self {
        Self { next: 1 }
    }

    pub(crate) fn allocate(&mut self) -> Result<u32, BuildError> {
        let slot = self.next;
        self.next = slot
            .checked_add(1)
            .ok_or_else(|| BuildError::Asset("texture slot ids exhausted".into()))?;
        Ok(slot)
    }
}

impl GameApp {
    pub fn particles(&self) -> &crate::particles::ParticlePool {
        self.fx.particles()
    }
    pub fn particles_mut(&mut self) -> &mut crate::particles::ParticlePool {
        self.fx.particles_mut()
    }

    /// Load an atlas relative to the current scene; hosts upload it on the next frame.
    /// Existing references retain their slot and do not trigger another upload.
    pub fn load_atlas(&mut self, reference: &str) -> Result<u32, BuildError> {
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

    /// Load MSDF font metadata relative to the current scene, preserving existing slots.
    pub fn load_font(&mut self, reference: &str) -> Result<u32, BuildError> {
        if let Some(asset) = self.fonts.get(reference) {
            return Ok(asset.texture_slot_id);
        }
        let source = self
            .asset_source
            .as_ref()
            .ok_or_else(|| BuildError::Asset("runtime loading requires an asset source".into()))?;
        let base = self.scene_path.parent().unwrap_or_else(|| Path::new("."));
        let meta_path = resolve_reference(&self.asset_root, base, reference)?;
        let meta: MsdfFontMeta = read_json(source.as_ref(), &meta_path)?;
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
