//! Revision-gated preview uploads. Previous owners are only passed within the
//! same GameApp and GPU device, never across device recreation.
use mp_render::WgpuBackend;
use mp_render_2d::{Renderer2D, Texture2D};
use mp_runtime::GameApp;
use std::collections::BTreeMap;
use std::sync::Arc;

pub(super) fn revisions(app: &GameApp) -> (u64, u64) {
    (app.scene_revision(), app.asset_revision())
}

struct Binding {
    generation: u64,
    texture: Arc<Texture2D>,
}

pub(super) struct PreviewTextures {
    uploaded: (u64, u64),
    owners: BTreeMap<u32, Binding>,
}

impl PreviewTextures {
    pub(super) fn matches(&self, app: &GameApp) -> bool {
        self.uploaded == revisions(app)
    }

    /// Destroy GPU textures owned exclusively by this set (not shared with a replacement).
    pub(super) fn destroy(self, backend: &mut dyn mp_render::GpuBackend) {
        for (_, binding) in self.owners {
            if let Ok(tex) = Arc::try_unwrap(binding.texture) {
                tex.destroy(backend);
            }
        }
    }
}

fn cleanup_staged(
    owners: BTreeMap<u32, Binding>,
    uploaded: Vec<Arc<Texture2D>>,
    backend: &mut dyn mp_render::GpuBackend,
) {
    // Drop the staged map first so newly uploaded Arcs drop to strong_count 1.
    drop(owners);
    for tex in uploaded {
        if let Ok(owned) = Arc::try_unwrap(tex) {
            owned.destroy(backend);
        }
    }
}

pub(super) fn upload_preview_textures(
    app: &GameApp,
    renderer: &mut Renderer2D,
    backend: &mut WgpuBackend,
    previous: Option<&PreviewTextures>,
) -> Result<PreviewTextures, String> {
    let mut owners = BTreeMap::new();
    let mut newly_uploaded = Vec::new();
    for upload in app.texture_uploads() {
        // A push and pop can both happen between redraws. Active reloads and
        // slot reuse change the generation; a round trip through the stack does not.
        let cached = previous
            .and_then(|old| old.owners.get(&upload.slot))
            .filter(|old| old.generation == upload.generation);
        let texture = match cached {
            Some(old) => Arc::clone(&old.texture),
            None => match upload.load(backend) {
                Ok(tex) => {
                    let arc = Arc::new(tex);
                    newly_uploaded.push(Arc::clone(&arc));
                    arc
                }
                Err(error) => {
                    cleanup_staged(owners, newly_uploaded, backend);
                    return Err(error);
                }
            },
        };
        owners.insert(
            upload.slot,
            Binding {
                generation: upload.generation,
                texture,
            },
        );
    }
    // Only a complete staged set can advance the drawable revision.
    for (&slot, binding) in &owners {
        if let Err(error) = renderer.register_texture_at(backend, slot, binding.texture.id) {
            cleanup_staged(owners, newly_uploaded, backend);
            return Err(format!("texture slot {slot} bind group failed: {error}"));
        }
    }
    renderer.retain_texture_slots(backend, |slot| owners.contains_key(&slot));
    Ok(PreviewTextures {
        uploaded: revisions(app),
        owners,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use mp_platform::AssetSource;
    use std::path::Path;
    use std::sync::atomic::{AtomicBool, Ordering};

    const SCENE: &str = r#"{"name":"empty","canvas":{"width":32,"height":32}}"#;

    #[derive(Default)]
    struct Images {
        metadata_missing: AtomicBool,
        image_missing: AtomicBool,
    }

    impl AssetSource for Images {
        fn read_bytes(&self, path: &Path) -> std::io::Result<Vec<u8>> {
            match path.to_str().unwrap() {
                "overlay.json" => Ok(SCENE.as_bytes().to_vec()),
                "art.json" if !self.metadata_missing.load(Ordering::Relaxed) => {
                    Ok(br#"{"image":"art.rgba","width":1,"height":1}"#.to_vec())
                }
                "font.json" if !self.metadata_missing.load(Ordering::Relaxed) => {
                    Ok(br#"{"image":"font.rgba","width":1,"height":1,"size":12,"px_range":4,"line_height":14}"#.to_vec())
                }
                "art.rgba" | "font.rgba" if !self.image_missing.load(Ordering::Relaxed) => {
                    Ok(vec![255; 4])
                }
                _ => Err(std::io::ErrorKind::NotFound.into()),
            }
        }
    }

    fn app(source: &Arc<Images>) -> GameApp {
        let scene = mp_schema::validate_scene("scene.json", SCENE).unwrap();
        GameApp::from_scene_with_source(scene, 1, source.clone(), "scene.json").unwrap()
    }

    #[test]
    fn frozen_uploads_keep_committed_metadata_and_pixels_through_pop() {
        let source = Arc::new(Images::default());
        let mut app = app(&source);
        app.load_atlas("art.json").unwrap();
        app.load_font("font.json").unwrap();
        source.metadata_missing.store(true, Ordering::Relaxed);
        let mut h = mp_render_2d::HeadlessRenderer::new(8, 8).unwrap();
        let format = h.renderer().format();
        let backend = h.backend_mut();
        let mut r = Renderer2D::new(backend, format).unwrap();
        let base = upload_preview_textures(&app, &mut r, backend, None).unwrap();
        source.image_missing.store(true, Ordering::Relaxed);
        assert!(app.push_scene("overlay.json"));
        app.step();
        assert!(!base.matches(&app));
        let pushed = upload_preview_textures(&app, &mut r, backend, Some(&base)).unwrap();
        app.reload_assets().unwrap();
        assert!(!pushed.matches(&app));
        let reloaded = upload_preview_textures(&app, &mut r, backend, Some(&pushed)).unwrap();
        assert!(app.pop_scene());
        app.step();
        let popped = upload_preview_textures(&app, &mut r, backend, Some(&reloaded)).unwrap();
        // The same ticks may have run without an intermediate background upload.
        let coalesced = upload_preview_textures(&app, &mut r, backend, Some(&base)).unwrap();
        for slot in [1, 2] {
            assert!(Arc::ptr_eq(
                &base.owners[&slot].texture,
                &popped.owners[&slot].texture
            ));
            assert!(Arc::ptr_eq(
                &base.owners[&slot].texture,
                &coalesced.owners[&slot].texture
            ));
        }
    }

    #[test]
    fn failed_reused_slot_upload_blocks_drawing_until_a_complete_revision() {
        let source = Arc::new(Images::default());
        let mut app = app(&source);
        assert_eq!(app.load_atlas("art.json").unwrap(), 1);
        let mut h = mp_render_2d::HeadlessRenderer::new(8, 8).unwrap();
        let format = h.renderer().format();
        let backend = h.backend_mut();
        let mut r = Renderer2D::new(backend, format).unwrap();
        let first = upload_preview_textures(&app, &mut r, backend, None).unwrap();
        assert!(first.matches(&app));
        app.reload_assets().unwrap();
        assert_eq!(app.load_atlas("art.json").unwrap(), 1);
        assert!(app.push_scene("overlay.json"));
        app.step();
        source.image_missing.store(true, Ordering::Relaxed);
        assert!(upload_preview_textures(&app, &mut r, backend, Some(&first)).is_err());
        assert!(!first.matches(&app));
        source.image_missing.store(false, Ordering::Relaxed);
        app.reload_assets().unwrap();
        let recovered = upload_preview_textures(&app, &mut r, backend, Some(&first)).unwrap();
        assert!(recovered.matches(&app));
        assert!(!Arc::ptr_eq(
            &first.owners[&1].texture,
            &recovered.owners[&1].texture
        ));
    }

    #[test]
    fn cleanup_staged_drops_owners_before_destroying_new_uploads() {
        let mut h = mp_render_2d::HeadlessRenderer::new(8, 8).unwrap();
        let backend = h.backend_mut();
        let tex = Arc::new(Texture2D::white(backend).unwrap());
        let id = tex.id;
        let mut owners = BTreeMap::new();
        owners.insert(
            1,
            Binding {
                generation: 1,
                texture: Arc::clone(&tex),
            },
        );
        cleanup_staged(owners, vec![tex], backend);
        // If owners had not been dropped first, Arc::try_unwrap would have left
        // the texture alive and binding it would still succeed.
        let mut r = Renderer2D::new(backend, mp_render::TextureFormat::Rgba8UnormSrgb).unwrap();
        assert!(r.register_texture_at(backend, 1, id).is_err());
    }
}
