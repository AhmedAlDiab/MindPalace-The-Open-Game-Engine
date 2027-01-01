//! Slot/generation-keyed retained texture uploads for the browser render host.
//!
//! A replaced set is only registered after every changed upload succeeds, so a
//! failed reload keeps the previously committed texture cache drawable.

use std::collections::BTreeMap;
use std::rc::Rc;

use mp_render::WgpuBackend;
use mp_render_2d::{Renderer2D, Texture2D};
use mp_runtime::GameApp;

use crate::WebError;

/// One committed GPU texture and the runtime generation that produced it.
pub(crate) struct CachedTexture {
    pub(crate) generation: u64,
    pub(crate) texture: Rc<Texture2D>,
}

/// Retained textures keyed by runtime texture slot.
pub(crate) type TextureCache = BTreeMap<u32, CachedTexture>;

/// Destroy textures owned exclusively by `cache` (not retained in a replacement).
pub(crate) fn destroy_cache(cache: TextureCache, backend: &mut WgpuBackend) {
    for (_, entry) in cache {
        if let Ok(tex) = Rc::try_unwrap(entry.texture) {
            tex.destroy(backend);
        }
    }
}

/// Load any new or changed uploads and register the complete staged set.
pub(crate) async fn load_uploads(
    app: &GameApp,
    backend: &mut WgpuBackend,
    renderer: &mut Renderer2D,
    previous: Option<&TextureCache>,
) -> Result<TextureCache, WebError> {
    let mut staged = TextureCache::new();
    let mut newly_uploaded = Vec::new();
    for upload in app.texture_uploads() {
        if upload.slot == 0 {
            cleanup_staged(staged, newly_uploaded, backend);
            return Err(WebError::new("texture upload uses reserved slot 0"));
        }
        if upload.generation == 0 {
            cleanup_staged(staged, newly_uploaded, backend);
            return Err(WebError::new(format!(
                "texture upload slot {} has invalid generation 0",
                upload.slot
            )));
        }
        if staged.contains_key(&upload.slot) {
            cleanup_staged(staged, newly_uploaded, backend);
            return Err(WebError::new(format!(
                "duplicate texture upload for slot {} (generation {})",
                upload.slot, upload.generation
            )));
        }
        let cached = previous
            .and_then(|cache| cache.get(&upload.slot))
            .filter(|entry| entry.generation == upload.generation)
            .map(|entry| Rc::clone(&entry.texture));
        let texture = match cached {
            Some(texture) => texture,
            None => {
                let loaded = match upload.load_async(backend).await {
                    Ok(tex) => Rc::new(tex),
                    Err(error) => {
                        cleanup_staged(staged, newly_uploaded, backend);
                        return Err(WebError::new(format!(
                            "texture upload failed for slot {} generation {}: {error}",
                            upload.slot, upload.generation
                        )));
                    }
                };
                newly_uploaded.push(Rc::clone(&loaded));
                loaded
            }
        };
        staged.insert(
            upload.slot,
            CachedTexture {
                generation: upload.generation,
                texture,
            },
        );
    }

    let unchanged = previous.is_some_and(|old| {
        old.len() == staged.len()
            && staged.iter().all(|(&slot, binding)| {
                old.get(&slot).is_some_and(|cached| {
                    cached.generation == binding.generation
                        && Rc::ptr_eq(&cached.texture, &binding.texture)
                })
            })
    });
    if !unchanged {
        let mut applied_slots: Vec<u32> = Vec::with_capacity(staged.len());
        for (&slot, binding) in &staged {
            if let Err(error) = renderer.register_texture_at(backend, slot, binding.texture.id) {
                for prev_slot in applied_slots {
                    if let Some(prev_entry) = previous.and_then(|old| old.get(&prev_slot)) {
                        let _ =
                            renderer.register_texture_at(backend, prev_slot, prev_entry.texture.id);
                    } else {
                        renderer.remove_texture(backend, prev_slot);
                    }
                }
                cleanup_staged(staged, newly_uploaded, backend);
                return Err(WebError::new(format!(
                    "texture slot {slot} bind group failed: {error}"
                )));
            }
            applied_slots.push(slot);
        }
        renderer.retain_texture_slots(backend, |slot| staged.contains_key(&slot));
    }
    Ok(staged)
}

fn cleanup_staged(staged: TextureCache, uploaded: Vec<Rc<Texture2D>>, backend: &mut WgpuBackend) {
    // Drop the staged map first so newly uploaded Rcs drop to strong_count 1.
    drop(staged);
    for tex in uploaded {
        if let Ok(owned) = Rc::try_unwrap(tex) {
            owned.destroy(backend);
        }
    }
}
