//! Flat UI, visibility, audio, and haptic bindings for the `mp.*` Luau table.

use std::sync::{Arc, Mutex};

use mlua::{FromLua, Lua, Table, Value};
use mp_platform::HapticPrimitive;
use mp_schema::{NineSlice, ShapeSdf, SpriteRenderer, TextMsdf};

use crate::bridge::args::{legacy_id, scoped};
use crate::{ScriptError, map_mlua_error};

const VISUAL_KINDS: usize = 4;
const VISIBILITY_SLOTS: usize = 256;

#[derive(Clone, Copy)]
struct HiddenEntry {
    id: u64,
    alpha: [Option<f32>; VISUAL_KINDS],
}

/// Bounded per-VM storage for authored alpha values hidden by `mp.set_visible`.
struct VisibilityMemory {
    entries: [Option<HiddenEntry>; VISIBILITY_SLOTS],
    evict: usize,
}

impl VisibilityMemory {
    const fn new() -> Self {
        Self {
            entries: [None; VISIBILITY_SLOTS],
            evict: 0,
        }
    }

    fn slot(&mut self, id: u64) -> Option<&mut HiddenEntry> {
        for entry in &mut self.entries {
            if let Some(entry) = entry
                && entry.id == id
            {
                return Some(entry);
            }
        }
        None
    }

    fn record(&mut self, id: u64, kind: usize, alpha: f32) {
        if let Some(entry) = self.slot(id) {
            if entry.alpha[kind].is_none() {
                entry.alpha[kind] = Some(alpha);
            }
            return;
        }
        let index = match self.entries.iter().position(Option::is_none) {
            Some(index) => index,
            None => {
                let index = self.evict;
                self.evict = (self.evict + 1) % VISIBILITY_SLOTS;
                index
            }
        };
        let mut alpha_values = [None; VISUAL_KINDS];
        alpha_values[kind] = Some(alpha);
        self.entries[index] = Some(HiddenEntry {
            id,
            alpha: alpha_values,
        });
    }

    fn take(&mut self, id: u64, kind: usize) -> Option<f32> {
        let entry = self.slot(id)?;
        entry.alpha[kind].take()
    }

    fn prune(&mut self, id: u64) {
        if let Some(index) = self.entries.iter().position(|entry| {
            matches!(
                entry,
                Some(entry) if entry.id == id && entry.alpha.iter().all(Option::is_none)
            )
        }) {
            self.entries[index] = None;
        }
    }
}

fn set_alpha(alpha: &mut f32, visible: bool, store: &mut VisibilityMemory, id: u64, kind: usize) {
    if visible {
        if let Some(restored) = store.take(id, kind) {
            *alpha = restored;
        }
    } else {
        store.record(id, kind, *alpha);
        *alpha = 0.0;
    }
}

/// Install visibility, flat HUD operations, sound and haptics.
pub fn install_ui_bridge(lua: &Lua, mp: &Table) -> Result<(), ScriptError> {
    bind_visibility(lua, mp).map_err(|err| map_mlua_error(err, "<bridge_ui>"))?;
    bind_ui(lua, mp).map_err(|err| map_mlua_error(err, "<bridge_ui>"))
}

fn bind_ui(lua: &Lua, mp: &Table) -> mlua::Result<()> {
    crate::bridge::bind_hud(lua, mp)?;

    crate::bridge::bind_audio(lua, mp)?;

    let haptic_fn = lua.create_function(|lua, kind: Value| {
        scoped(
            || {
                let kind = mlua::LuaString::from_lua(kind, lua).ok()?;
                let kind = kind.to_str().ok()?;
                match &*kind {
                    "tick" => Some(HapticPrimitive::Tick),
                    "click" => Some(HapticPrimitive::Click),
                    "low_tick" => Some(HapticPrimitive::LowTick),
                    "thud" => Some(HapticPrimitive::Thud),
                    "heavy_impact" => Some(HapticPrimitive::HeavyImpact),
                    _ => None,
                }
            },
            |app, primitive| app.request_haptic((primitive, 1.0)),
        )
    })?;
    mp.set("haptic", haptic_fn)
}

fn bind_visibility(lua: &Lua, mp: &Table) -> mlua::Result<()> {
    let vis_fn = lua.create_function(|lua, id: Value| {
        scoped(
            || legacy_id(lua, id),
            |app, id| {
                let entity = app.world().entity(id)?;
                let world = app.world().world();
                if let Ok(s) = world.get::<&ShapeSdf>(entity) {
                    return Some(s.fill[3] > 0.0);
                }
                if let Ok(s) = world.get::<&SpriteRenderer>(entity) {
                    return Some(s.color[3] > 0.0);
                }
                if let Ok(s) = world.get::<&NineSlice>(entity) {
                    return Some(s.color[3] > 0.0);
                }
                if let Ok(s) = world.get::<&TextMsdf>(entity) {
                    return Some(s.color[3] > 0.0);
                }
                None
            },
        )
    })?;
    mp.set("visible", vis_fn)?;

    let hidden = Arc::new(Mutex::new(VisibilityMemory::new()));
    let set_vis_fn = lua.create_function(move |lua, (id, visible): (Value, Value)| {
        scoped(
            || Some((legacy_id(lua, id)?, bool::from_lua(visible, lua).ok()?)),
            |app, (id, visible)| {
                let raw = id.0;
                let Some(entity) = app.world().entity(id) else {
                    return false;
                };
                let world = app.world_mut().world_mut();
                let mut guard = hidden.lock().unwrap_or_else(|err| err.into_inner());
                let store = &mut *guard;
                let mut hit = false;
                if let Ok(mut s) = world.get::<&mut ShapeSdf>(entity) {
                    hit = true;
                    set_alpha(&mut s.fill[3], visible, store, raw, 0);
                }
                if let Ok(mut s) = world.get::<&mut SpriteRenderer>(entity) {
                    hit = true;
                    set_alpha(&mut s.color[3], visible, store, raw, 1);
                }
                if let Ok(mut s) = world.get::<&mut NineSlice>(entity) {
                    hit = true;
                    set_alpha(&mut s.color[3], visible, store, raw, 2);
                }
                if let Ok(mut s) = world.get::<&mut TextMsdf>(entity) {
                    hit = true;
                    set_alpha(&mut s.color[3], visible, store, raw, 3);
                }
                if visible && hit {
                    store.prune(raw);
                }
                hit
            },
        )
    })?;
    mp.set("set_visible", set_vis_fn)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn visibility_memory_tracks_components_and_bounds_slots() {
        let mut store = VisibilityMemory::new();
        let mut shape = 0.25_f32;
        let mut sprite = 0.75_f32;
        set_alpha(&mut shape, false, &mut store, 7, 0);
        set_alpha(&mut sprite, false, &mut store, 7, 1);
        assert_eq!((shape, sprite), (0.0, 0.0));
        set_alpha(&mut shape, true, &mut store, 7, 0);
        set_alpha(&mut sprite, true, &mut store, 7, 1);
        assert_eq!((shape, sprite), (0.25, 0.75));
        store.prune(7);
        assert!(store.entries.iter().all(Option::is_none));

        let mut visible = 0.6_f32;
        set_alpha(&mut visible, true, &mut store, 7, 0);
        assert_eq!(visible, 0.6);
        let mut transparent = 0.0_f32;
        set_alpha(&mut transparent, true, &mut store, 7, 0);
        assert_eq!(transparent, 0.0);

        for id in 1..=(VISIBILITY_SLOTS as u64 + 4) {
            let mut hidden = 0.5_f32;
            set_alpha(&mut hidden, false, &mut store, id, 0);
        }
        assert!(store.entries.iter().all(Option::is_some));
        assert!(store.slot(1).is_none());
        assert!(store.slot(VISIBILITY_SLOTS as u64 + 4).is_some());
    }

    #[test]
    fn zero_alpha_is_recorded_and_eviction_preserves_current_alpha() {
        let mut store = VisibilityMemory::new();
        let mut zero = 0.0_f32;
        set_alpha(&mut zero, false, &mut store, 99, 0);
        assert_eq!(store.slot(99).unwrap().alpha[0], Some(0.0));
        zero = 0.42;
        set_alpha(&mut zero, true, &mut store, 99, 0);
        assert_eq!(zero, 0.0);

        for id in 1..=(VISIBILITY_SLOTS as u64 + 2) {
            let mut hidden = 0.8_f32;
            set_alpha(&mut hidden, false, &mut store, id, 0);
        }
        assert!(store.slot(1).is_none());
        let mut evicted_zero = 0.0_f32;
        set_alpha(&mut evicted_zero, true, &mut store, 1, 0);
        assert_eq!(evicted_zero, 0.0);
        let mut evicted_partial = 0.35_f32;
        set_alpha(&mut evicted_partial, true, &mut store, 1, 0);
        assert_eq!(evicted_partial, 0.35);
    }
}
