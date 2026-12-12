//! Explicit runtime metadata loading, using the scene's contained asset source.
use crate::{AtlasAsset, BuildError, FontAsset, GameApp, read_json, resolve_reference};
use mp_schema::assets::{AtlasMeta, MsdfFontMeta};
use std::path::Path;

impl GameApp {
    pub fn particles(&self) -> &crate::particles::ParticlePool {
        &self.particles
    }
    pub fn particles_mut(&mut self) -> &mut crate::particles::ParticlePool {
        &mut self.particles
    }

    fn next_texture_slot(&self) -> u32 {
        self.atlases
            .values()
            .map(|a| a.texture_slot_id)
            .chain(self.fonts.values().map(|a| a.texture_slot_id))
            .max()
            .unwrap_or(0)
            + 1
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
        let texture_slot_id = self.next_texture_slot();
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
        let texture_slot_id = self.next_texture_slot();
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
}
