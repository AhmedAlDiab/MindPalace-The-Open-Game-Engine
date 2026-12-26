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

/// Load any new or changed uploads and register the complete staged set.
pub(crate) async fn load_uploads(
    app: &GameApp,
    backend: &mut WgpuBackend,
    renderer: &mut Renderer2D,
    previous: Option<&TextureCache>,
) -> Result<TextureCache, WebError> {
    let mut staged = TextureCache::new();
    for upload in app.texture_uploads() {
        if upload.slot == 0 {
            return Err(WebError::new("texture upload uses reserved slot 0"));
        }
        if upload.generation == 0 {
            return Err(WebError::new(format!(
                "texture upload slot {} has invalid generation 0",
                upload.slot
            )));
        }
        if staged.contains_key(&upload.slot) {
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
            None => Rc::new(upload.load_async(backend).await.map_err(|error| {
                WebError::new(format!(
                    "texture upload failed for slot {} generation {}: {error}",
                    upload.slot, upload.generation
                ))
            })?),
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
        for (&slot, binding) in &staged {
            renderer.register_texture_at(backend, slot, binding.texture.id);
        }
        renderer.retain_texture_slots(backend, |slot| staged.contains_key(&slot));
    }
    Ok(staged)
}
