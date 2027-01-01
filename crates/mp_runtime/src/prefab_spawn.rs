//! Cold-path instantiation of a single runtime-owned scene prefab.

use mp_core::StableId;
use mp_render_2d::glyph_for;
use mp_schema::assets::{AtlasFrame, MsdfFontMeta};
use mp_schema::{EntityDef, Scene, ValidationReport, validate::validate_scene_semantics};

use crate::{GameApp, runtime_assets::check_active_reference};

impl GameApp {
    /// Largest handle in the contiguous safe integer range of a double-based VM.
    pub const MAX_EXACT_SCRIPT_ID: u64 = mp_core::MAX_EXACT_SCRIPT_ID;

    /// Spawn an unnamed, runtime-owned copy at `(x, y)`, retaining rotation and scale.
    /// Supports Transform, ShapeSdf, ScreenSpace, Collider2d, SpriteRenderer,
    /// NineSlice and TextMsdf. Referenced frames and fonts must already be active.
    /// Camera, hierarchy, tilemap and custom material templates are unsupported.
    ///
    /// This structural operation allocates for validation, component copies and
    /// ECS storage. It performs no asset I/O. Failure does not consume an ID.
    pub fn try_spawn_prefab(&mut self, prefab: &str, x: f32, y: f32) -> Option<StableId> {
        if !x.is_finite() || !y.is_finite() || prefab.trim().is_empty() {
            return None;
        }
        let mut def = self.validated_prefab(prefab)?;
        let transform = def.components.transform.get_or_insert_default();
        transform.x = x;
        transform.y = y;

        let (id, entity) = self.world.try_spawn_bounded(Self::MAX_EXACT_SCRIPT_ID)?;
        self.names.insert(id, None);
        // Like GameApp::spawn, leave this ID out of scene_owned across reloads.
        self.sync_scene_components(id, entity, &def);
        Some(id)
    }

    fn validated_prefab(&self, name: &str) -> Option<EntityDef> {
        let components = &self.scene.prefabs.get(name)?.components;
        if components.camera_2d.is_some()
            || components.camera_3d.is_some()
            || components.parent.is_some()
            || components.tilemap.is_some()
            || components.material_2d.is_some()
            || components
                .shape_sdf
                .as_ref()
                .is_some_and(|s| !s.z_layer.is_finite())
        {
            return None;
        }
        if let Some(sprite) = &components.sprite_renderer {
            self.require_active_frame(&sprite.atlas, &sprite.frame)?;
        }
        if let Some(nine) = &components.nine_slice {
            let frame = self.require_active_frame(&nine.atlas, &nine.frame)?;
            let [left, top, right, bottom] = nine.border;
            // Match the asset validator's source-pixel tolerance before rendering clamps.
            if left + right > frame.w as f32 + 0.01 || top + bottom > frame.h as f32 + 0.01 {
                return None;
            }
        }
        if let Some(text) = &components.text_msdf {
            check_active_reference(&text.font).ok()?;
            let font = self.font_asset(&text.font)?;
            if !font_supports_text(&font.meta, &text.text) {
                return None;
            }
        }

        // Unused prefab definitions have not necessarily passed entity validation.
        // Check just the original template, before replacing even its position.
        let mut probe = Scene {
            version: self.scene.version,
            name: self.scene.name.clone(),
            demo_motion: false,
            canvas: self.scene.canvas.clone(),
            root_entities: vec![EntityDef {
                id: None,
                name: None,
                components: components.clone(),
            }],
            ui: None,
            tweens: Vec::new(),
            transitions: Vec::new(),
            particle_emitters: Vec::new(),
            flipbooks: Vec::new(),
            prefabs: Default::default(),
            instances: Vec::new(),
        };
        let mut report = ValidationReport::default();
        validate_scene_semantics("prefab", &probe, &mut report);
        if !report.is_ok() {
            return None;
        }
        probe.root_entities.pop()
    }

    pub(crate) fn require_active_frame(&self, atlas: &str, frame: &str) -> Option<&AtlasFrame> {
        check_active_reference(atlas).ok()?;
        let meta = &self.atlases.get(atlas)?.meta;
        let rect = meta.frames.get(frame)?;
        ((1..=16_384).contains(&meta.width)
            && (1..=16_384).contains(&meta.height)
            && rect.w > 0
            && rect.h > 0
            && rect.x.checked_add(rect.w)? <= meta.width
            && rect.y.checked_add(rect.h)? <= meta.height)
            .then_some(rect)
    }
}

fn font_supports_text(meta: &MsdfFontMeta, text: &str) -> bool {
    let valid_metrics = (1..=16_384).contains(&meta.width)
        && (1..=16_384).contains(&meta.height)
        && meta.size > 0.0
        && meta.size <= 4096.0
        && (0.5..=64.0).contains(&meta.px_range)
        && meta.line_height.is_finite()
        && meta.line_height > 0.0;
    if !valid_metrics {
        return false;
    }

    text.chars().all(|ch| {
        if ch == '\n' {
            return true;
        }
        let Some(glyph) = glyph_for(meta, ch) else {
            return ch.is_whitespace();
        };
        if !glyph.advance.is_finite() {
            return false;
        }
        // Layout permits advance-only whitespace but skips zero-area glyphs.
        if glyph.w == 0 || glyph.h == 0 {
            return ch.is_whitespace();
        }
        glyph.offset_x.is_finite()
            && glyph.offset_y.is_finite()
            && glyph
                .x
                .checked_add(glyph.w)
                .is_some_and(|x| x <= meta.width)
            && glyph
                .y
                .checked_add(glyph.h)
                .is_some_and(|y| y <= meta.height)
    })
}
