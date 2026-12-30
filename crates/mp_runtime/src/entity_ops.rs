//! Scoped component accessors, world layer clarity aliases, and `"Custom"` data access.

use std::collections::BTreeMap;

use mp_core::StableId;
use mp_ecs::MpWorld;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{GameApp, TouchEvent};

/// Lightweight visibility/selection group tag stored on entities.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub struct EntityGroup(pub u16);

impl GameApp {
    /// Copy the current tick's touch events into a caller-owned slice with zero heap allocations.
    ///
    /// Returns the number of events copied (`touches.len().min(out.len())`).
    pub fn copy_touches_into(&self, out: &mut [TouchEvent]) -> usize {
        let src = self.touch_events();
        let n = src.len().min(out.len());
        out[..n].copy_from_slice(&src[..n]);
        n
    }

    /// Assign or replace an [`EntityGroup`] tag on `id`.
    ///
    /// Returns `false` when `id` does not exist in the world.
    pub fn set_entity_group(&mut self, id: StableId, group: EntityGroup) -> bool {
        self.set_component(id, group)
    }

    /// Copy all entity IDs carrying `group` into `out` in deterministic [`StableId`] order.
    ///
    /// Performs zero heap allocations and returns the number of IDs written.
    pub fn entities_in_group_into(&self, group: EntityGroup, out: &mut [StableId]) -> usize {
        let mut count = 0usize;
        for id in self.world.ids() {
            if count >= out.len() {
                break;
            }
            if self
                .world
                .get::<&EntityGroup>(id)
                .is_ok_and(|g| *g == group)
            {
                out[count] = id;
                count += 1;
            }
        }
        count
    }

    /// Show or hide every entity belonging to `group` using [`Self::set_visible`].
    ///
    /// Returns the number of entities updated.
    pub fn set_group_visible(&mut self, group: EntityGroup, visible: bool) -> usize {
        let mut buf = [StableId(0); 256];
        let mut total = 0usize;
        let mut last_seen: Option<StableId> = None;
        loop {
            let mut count = 0usize;
            for id in self.world.ids() {
                if last_seen.is_some_and(|prev| id <= prev) {
                    continue;
                }
                if self
                    .world
                    .get::<&EntityGroup>(id)
                    .is_ok_and(|g| *g == group)
                {
                    buf[count] = id;
                    count += 1;
                    if count == buf.len() {
                        break;
                    }
                }
            }
            if count == 0 {
                break;
            }
            for &id in &buf[..count] {
                if self.set_visible(id, visible) {
                    total += 1;
                }
            }
            last_seen = Some(buf[count - 1]);
            if count < buf.len() {
                break;
            }
        }
        total
    }

    /// Read a single component inside a tight scope so callers never hold a
    /// `hecs::Ref` borrow across subsequent `app.*` calls.
    pub fn with_component<T: mp_ecs::Component, R>(
        &self,
        id: StableId,
        f: impl FnOnce(&T) -> R,
    ) -> Option<R> {
        let comp = self.world.get::<&T>(id).ok()?;
        Some(f(&comp))
    }

    /// Mutate a single component inside a tight scope so callers never hit
    /// borrow-checker conflicts when calling `app.*` immediately afterward.
    pub fn update_component<T: mp_ecs::Component, R>(
        &mut self,
        id: StableId,
        f: impl FnOnce(&mut T) -> R,
    ) -> Option<R> {
        let mut comp = self.world.get::<&mut T>(id).ok()?;
        Some(f(&mut comp))
    }

    /// Borrow the deterministic [`MpWorld`] layer (alias of [`Self::world`]).
    pub fn mp_world(&self) -> &MpWorld {
        &self.world
    }

    /// Mutably borrow the deterministic [`MpWorld`] layer (alias of [`Self::world_mut`]).
    pub fn mp_world_mut(&mut self) -> &mut MpWorld {
        &mut self.world
    }

    /// Borrow the underlying raw `hecs::World` component storage.
    pub fn ecs(&self) -> &mp_ecs::World {
        self.world.world()
    }

    /// Mutably borrow the underlying raw `hecs::World` for component edits.
    ///
    /// Spawning, despawning, or clearing directly here invalidates the
    /// [`StableId`] index; use [`Self::spawn`] and [`Self::despawn`] instead.
    pub fn ecs_mut(&mut self) -> &mut mp_ecs::World {
        self.world.world_mut()
    }

    /// Return the entity's extensible `"Custom"` JSON property map, if present.
    pub fn custom_data(&self, id: StableId) -> Option<&BTreeMap<String, Value>> {
        self.custom_data.get(&id).map(|d| &d.0)
    }

    /// Update an entity's [`mp_schema::Visible`] component, inserting one if absent.
    ///
    /// Returns `false` only when `id` does not exist in the world.
    pub fn set_visible(&mut self, id: StableId, visible: bool) -> bool {
        if let Ok(mut comp) = self.world.get::<&mut mp_schema::Visible>(id) {
            comp.0 = visible;
            return true;
        }
        let Some(entity) = self.world.entity(id) else {
            return false;
        };
        self.world
            .world_mut()
            .insert_one(entity, mp_schema::Visible(visible))
            .is_ok()
    }

    /// Return whether `id` is considered visible (defaults to `true` unless `Visible(false)`).
    pub fn is_visible(&self, id: StableId) -> bool {
        !self
            .world
            .get::<&mp_schema::Visible>(id)
            .is_ok_and(|v| !v.0)
    }

    /// Insert or replace a single component on `id`.
    ///
    /// Returns `false` when `id` does not exist in the world.
    pub fn set_component<T: mp_ecs::Component>(&mut self, id: StableId, value: T) -> bool {
        let Some(entity) = self.world.entity(id) else {
            return false;
        };
        self.world.world_mut().insert_one(entity, value).is_ok()
    }

    /// Update an entity's [`mp_schema::TextMsdf`] text string if present.
    ///
    /// Returns `false` when `id` does not exist or has no `TextMsdf` component.
    pub fn set_text(&mut self, id: StableId, text: impl Into<String>) -> bool {
        let Ok(mut comp) = self.world.get::<&mut mp_schema::TextMsdf>(id) else {
            return false;
        };
        comp.text = text.into();
        true
    }

    /// Return the UI widget slot index for an authored widget `name` (deterministic lookup).
    pub fn ui_widget_id(&self, name: &str) -> Option<u16> {
        self.ui_widget_ids.get(name).copied()
    }

    /// Open a named modal (convenience alias for `ui_set_modal_open(name, true)`).
    pub fn ui_open_modal(&mut self, name: &str) -> bool {
        self.ui_set_modal_open(name, true)
    }

    /// Configure whether opening a modal automatically closes all other open modals.
    ///
    /// Defaults to `false` so stacked modals remain opt-in. Excluded from snapshot
    /// serialization and canonical state hashing.
    pub fn set_exclusive_modals(&mut self, exclusive: bool) {
        self.exclusive_modals = exclusive;
    }

    /// Return whether exclusive modal switching is enabled.
    pub fn exclusive_modals(&self) -> bool {
        self.exclusive_modals
    }

    /// Queue a [`crate::ui::WidgetEvent::Click`] event for the named widget so headless
    /// tests can drive UI interactions without constructing a [`crate::ui::UiTree`] by hand.
    pub fn click_ui_widget(&mut self, name: &str) -> bool {
        let Some(widget) = self.ui_widget_id(name) else {
            return false;
        };
        self.ui_events
            .push(crate::ui::WidgetEvent::Click { widget })
    }

    /// Spawn a scene-authored prefab at `(x, y)` (Rust parity with Luau `mp.spawn`).
    ///
    /// Returns a descriptive error string when coordinates are non-finite, the
    /// prefab name is empty or unknown, or the prefab uses unsupported or invalid components.
    pub fn spawn_prefab(&mut self, name: &str, x: f32, y: f32) -> Result<StableId, String> {
        if !x.is_finite() || !y.is_finite() {
            return Err("spawn_prefab coordinates must be finite".to_owned());
        }
        if name.trim().is_empty() {
            return Err("spawn_prefab name must not be empty".to_owned());
        }
        if !self.scene.prefabs.contains_key(name) {
            return Err(format!("unknown prefab `{name}`"));
        }
        self.try_spawn_prefab(name, x, y).ok_or_else(|| {
            format!("prefab `{name}` failed validation or uses unsupported components")
        })
    }

    /// Return `true` when running inside a headless simulation host (e.g. `mp sim`).
    pub fn is_headless(&self) -> bool {
        self.headless
    }

    /// Mark whether this app is running in headless simulation mode.
    ///
    /// Excluded from snapshot JSON and canonical state hashing so determinism hashes stay identical.
    pub fn set_headless(&mut self, headless: bool) {
        self.headless = headless;
    }
}

#[cfg(test)]
#[path = "entity_ops_tests.rs"]
mod entity_ops_tests;
