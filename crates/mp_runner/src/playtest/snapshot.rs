//! Additive snapshot state restoration using `mp_runtime` 0.16.0 public APIs.

use mp_core::StableId;
use mp_runtime::{GameApp, MAX_SIM_TICKS};
use mp_schema::{
    Camera2D, Collider2d, Material2d, NineSlice, ScreenSpace, ShapeSdf, SpriteRenderer, TextMsdf,
    Transform,
};
use serde::de::DeserializeOwned;
use serde_json::Value;

/// Entity and component counts reported after restoring a `--from` snapshot.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct RestoreCounts {
    pub(super) restored_entities: usize,
    pub(super) skipped_entities: usize,
    pub(super) skipped_components: usize,
}

pub(super) fn restore_snapshot(app: &mut GameApp, snap: &Value) -> Result<RestoreCounts, String> {
    let Some(obj) = snap.as_object() else {
        return Err("snapshot must be a JSON object".to_owned());
    };
    if let Some(tick) = obj.get("tick").and_then(Value::as_u64) {
        if tick > MAX_SIM_TICKS {
            return Err(format!("--from snapshot tick {tick} exceeds MAX_SIM_TICKS"));
        }
        if tick > 0 {
            app.run_ticks(tick);
        }
    }
    let Some(entities) = obj.get("entities").and_then(Value::as_array) else {
        return Err("snapshot missing `entities` array".to_owned());
    };
    let mut counts = RestoreCounts::default();
    for ent in entities {
        let Some(id) = ent.get("id").and_then(Value::as_u64) else {
            counts.skipped_entities += 1;
            continue;
        };
        let stable_id = StableId::new(id);
        let entity_exists = app.entity(stable_id).is_some();
        if !entity_exists && app.spawn_with_id(stable_id).is_none() {
            counts.skipped_entities += 1;
            continue;
        }
        counts.restored_entities += 1;
        if let Some(name) = ent.get("name").and_then(Value::as_str) {
            app.set_name(stable_id, Some(name.to_owned()));
        }
        let Some(components) = ent.get("components").and_then(Value::as_object) else {
            continue;
        };
        for (name, val) in components {
            match name.as_str() {
                "Transform" => restore_transform(app, stable_id, val)?,
                "ShapeSdf" => insert_comp::<ShapeSdf>(app, stable_id, val)?,
                "SpriteRenderer" => insert_comp::<SpriteRenderer>(app, stable_id, val)?,
                "NineSlice" => insert_comp::<NineSlice>(app, stable_id, val)?,
                "TextMsdf" => insert_comp::<TextMsdf>(app, stable_id, val)?,
                "Collider2d" => insert_comp::<Collider2d>(app, stable_id, val)?,
                "Camera2D" => insert_comp::<Camera2D>(app, stable_id, val)?,
                "ScreenSpace" => insert_comp::<ScreenSpace>(app, stable_id, val)?,
                "Material2d" => insert_comp::<Material2d>(app, stable_id, val)?,
                _ => counts.skipped_components += 1,
            }
        }
    }
    Ok(counts)
}

fn insert_comp<T: DeserializeOwned + Send + Sync + 'static>(
    app: &mut GameApp,
    stable_id: StableId,
    val: &Value,
) -> Result<(), String> {
    let comp: T = serde_json::from_value(val.clone()).map_err(|err| {
        format!(
            "failed to restore component {}: {err}",
            std::any::type_name::<T>()
        )
    })?;
    let Some(entity) = app.entity(stable_id) else {
        return Ok(());
    };
    app.world_mut()
        .world_mut()
        .insert_one(entity, comp)
        .map_err(|err| format!("failed to insert component: {err}"))
}

fn finite_f32(value: Option<&Value>, field: &str) -> Result<Option<f32>, String> {
    let Some(raw) = value.and_then(Value::as_f64) else {
        return Ok(None);
    };
    let narrowed = raw as f32;
    if !narrowed.is_finite() {
        return Err(format!(
            "non-finite --from snapshot Transform.{field}: {raw}"
        ));
    }
    Ok(Some(narrowed))
}

fn restore_transform(app: &mut GameApp, stable_id: StableId, tf: &Value) -> Result<(), String> {
    let x = finite_f32(tf.get("x"), "x")?;
    let y = finite_f32(tf.get("y"), "y")?;
    let rot = finite_f32(tf.get("rot").or_else(|| tf.get("rotation")), "rot")?;
    let scale_x = finite_f32(tf.get("scale_x"), "scale_x")?;
    let scale_y = finite_f32(tf.get("scale_y"), "scale_y")?;
    if let Ok(mut comp) = app.world_mut().get::<&mut Transform>(stable_id) {
        if let Some(v) = x {
            comp.x = v;
        }
        if let Some(v) = y {
            comp.y = v;
        }
        if let Some(v) = rot {
            comp.rot = v;
        }
        if let Some(v) = scale_x {
            comp.scale_x = v;
        }
        if let Some(v) = scale_y {
            comp.scale_y = v;
        }
    } else {
        let mut comp = Transform::default();
        if let Some(v) = x {
            comp.x = v;
        }
        if let Some(v) = y {
            comp.y = v;
        }
        if let Some(v) = rot {
            comp.rot = v;
        }
        if let Some(v) = scale_x {
            comp.scale_x = v;
        }
        if let Some(v) = scale_y {
            comp.scale_y = v;
        }
        if let Some(entity) = app.entity(stable_id) {
            let _ = app.world_mut().world_mut().insert_one(entity, comp);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use mp_schema::Scene;
    use serde_json::json;

    use super::*;

    fn test_app() -> GameApp {
        let scene: Scene = serde_json::from_str(
            r#"{"version":1,"name":"restore","canvas":{"width":64,"height":64},"root_entities":[{"id":1,"name":"player","components":{"Transform":{"x":10.0,"y":20.0}}}]}"#,
        )
        .unwrap();
        GameApp::from_scene(scene, 7).unwrap()
    }

    #[test]
    fn restores_tick_transform_builtin_component_and_spawned_entity() {
        let mut app = test_app();
        let snap = json!({
            "tick": 12,
            "entities": [
                {
                    "id": 1,
                    "name": "player",
                    "components": {
                        "Transform": {"x": 33.5, "y": 44.25},
                        "ShapeSdf": {"shape": "circle", "size": [12.0, 12.0]}
                    }
                },
                {
                    "id": 99,
                    "name": "late_enemy",
                    "components": {
                        "Transform": {"x": 5.0, "y": 6.0}
                    }
                }
            ]
        });
        let counts = restore_snapshot(&mut app, &snap).unwrap();
        assert_eq!(counts.restored_entities, 2);
        assert_eq!(counts.skipped_entities, 0);
        assert_eq!(counts.skipped_components, 0);
        assert_eq!(app.tick(), 12);
        let p = app.world().get::<&Transform>(StableId::new(1)).unwrap();
        assert_eq!((p.x, p.y, p.scale_x, p.scale_y), (33.5, 44.25, 1.0, 1.0));
        assert!(app.world().get::<&ShapeSdf>(StableId::new(1)).is_ok());
        let e = app.world().get::<&Transform>(StableId::new(99)).unwrap();
        assert_eq!((e.x, e.y), (5.0, 6.0));
        assert_eq!(app.find_named("late_enemy"), Some(StableId::new(99)));
    }

    #[test]
    fn rejects_non_finite_transform_values() {
        let mut app = test_app();
        let bad = json!({
            "tick": 1,
            "entities": [{"id": 1, "components": {"Transform": {"x": 1e40}}}]
        });
        let err = restore_snapshot(&mut app, &bad).unwrap_err();
        assert!(err.contains("non-finite"), "{err}");
    }
}
