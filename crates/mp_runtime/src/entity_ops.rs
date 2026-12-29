//! Scoped component accessors, world layer clarity aliases, and `"Custom"` data access.

use std::collections::BTreeMap;

use mp_core::StableId;
use mp_ecs::MpWorld;
use serde_json::Value;

use crate::GameApp;

impl GameApp {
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
mod tests {
    use super::*;
    use crate::particles::EmitterSpec;

    fn test_scene() -> mp_schema::Scene {
        serde_json::from_str(
            r#"{
                "version": 1,
                "name": "entity_ops",
                "canvas": { "width": 320, "height": 240 },
                "root_entities": [
                    {
                        "id": 1,
                        "name": "hero",
                        "components": {
                            "Transform": { "x": 10, "y": 20 }
                        }
                    }
                ],
                "prefabs": {
                    "dot": {
                        "components": {
                            "Transform": { "x": 0, "y": 0 },
                            "ShapeSdf": { "shape": "circle", "size": [10, 10] }
                        }
                    }
                },
                "ui": {
                    "root": {
                        "type": "stack",
                        "children": [
                            { "type": "button", "name": "start_btn", "label": "Play" }
                        ]
                    }
                }
            }"#,
        )
        .unwrap()
    }

    #[test]
    fn entity_ops_expose_particles_visibility_components_widgets_prefabs_and_headless() {
        let mut app = GameApp::from_scene(test_scene(), 7).unwrap();
        let hero = app.find_named("hero").unwrap();

        // particles / particles_mut
        let before = app.particles().alive();
        app.particles_mut()
            .emit(&EmitterSpec::default(), [0.0, 0.0], 4);
        assert!(app.particles().alive() >= before);

        // set_visible on missing Visible + is_visible + missing entity
        assert!(app.is_visible(hero));
        assert!(app.set_visible(hero, false));
        assert!(!app.is_visible(hero));
        assert!(app.set_visible(hero, true));
        assert!(app.is_visible(hero));
        assert!(!app.set_visible(StableId(999_999), false));
        assert!(app.is_visible(StableId(999_999)));

        // set_component / set_text
        assert!(app.set_component(
            hero,
            mp_schema::Transform {
                x: 42.0,
                y: 24.0,
                ..Default::default()
            }
        ));
        assert_eq!(
            app.with_component::<mp_schema::Transform, _>(hero, |t| (t.x, t.y)),
            Some((42.0, 24.0))
        );
        assert!(!app.set_component(StableId(999_999), mp_schema::Visible(true)));
        assert!(!app.set_text(hero, "nope"));
        assert!(app.set_component(
            hero,
            mp_schema::TextMsdf {
                font: "fonts/test.msdf.json".to_owned(),
                text: "old".to_owned(),
                size: 16.0,
                color: [1.0; 4],
                z_layer: 0.0,
                max_width: None,
                align: mp_schema::TextAlign::Left,
                dynamic: false,
            },
        ));
        assert!(app.set_text(hero, "new"));
        assert_eq!(
            app.with_component::<mp_schema::TextMsdf, _>(hero, |t| t.text.clone()),
            Some("new".to_owned())
        );

        // ui_widget_id complements ui_widget_name
        let btn_id = app.ui_widget_id("start_btn").expect("start_btn slot");
        assert_eq!(app.ui_widget_name(btn_id), Some("start_btn"));
        assert_eq!(app.ui_widget_id("missing_btn"), None);

        // spawn_prefab valid + errors
        let spawned = app.spawn_prefab("dot", 12.0, 34.0).expect("valid prefab");
        assert_eq!(
            app.with_component::<mp_schema::Transform, _>(spawned, |t| (t.x, t.y)),
            Some((12.0, 34.0))
        );
        assert!(
            app.spawn_prefab("nope", 0.0, 0.0)
                .unwrap_err()
                .contains("unknown prefab")
        );
        assert!(app.spawn_prefab("dot", f32::NAN, 0.0).is_err());

        // is_headless / set_headless is hash-neutral
        assert!(!app.is_headless());
        let h0 = app.snapshot().state_hash;
        app.set_headless(true);
        assert!(app.is_headless());
        let h1 = app.snapshot().state_hash;
        assert_eq!(h0, h1);
    }

    #[test]
    fn snapshot_round_trips_large_array_component_and_visible_only_dump_filters_hidden() {
        #[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
        struct GridBlob {
            #[serde(with = "mp_core::serde_array")]
            cells: [u8; 224],
        }

        let mut app = GameApp::from_scene(test_scene(), 7).unwrap();
        app.register_component::<GridBlob>("GridBlob");
        let hero = app.find_named("hero").unwrap();
        let mut cells = [0u8; 224];
        cells[0] = 42;
        cells[223] = 99;
        assert!(app.set_component(hero, GridBlob { cells }));
        let snap = app.snapshot();
        let ent = snap.entities.iter().find(|e| e.id == hero.raw()).unwrap();
        let blob_val = ent
            .components
            .get("GridBlob")
            .expect("GridBlob in snapshot");
        let round_tripped: GridBlob = serde_json::from_value(blob_val.clone()).unwrap();
        assert_eq!(round_tripped.cells[0], 42);
        assert_eq!(round_tripped.cells[223], 99);

        assert!(app.set_visible(hero, false));
        let dump_all: serde_json::Value =
            serde_json::from_str(&app.dump_state_string(false)).unwrap();
        let all_entities = dump_all["entities"].as_array().unwrap();
        assert!(
            all_entities
                .iter()
                .any(|e| e["id"] == hero.raw() && e["components"]["Visible"] == false)
        );
        let dump_vis: serde_json::Value =
            serde_json::from_str(&app.dump_state_string(true)).unwrap();
        let vis_entities = dump_vis["entities"].as_array().unwrap();
        assert!(!vis_entities.iter().any(|e| e["id"] == hero.raw()));
    }
}
