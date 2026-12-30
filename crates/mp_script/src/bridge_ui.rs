//! Flat UI, visibility, audio, and haptic bindings for the `mp.*` Luau table.

use mlua::{FromLua, Lua, Table, Value};
use mp_platform::HapticPrimitive;

use crate::bridge::args::{legacy_id, scoped};
use crate::{ScriptError, map_mlua_error};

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
            |app, id| app.world().entity(id).map(|_| app.is_visible(id)),
        )
    })?;
    mp.set("visible", vis_fn)?;

    let set_vis_fn = lua.create_function(|lua, (id, visible): (Value, Value)| {
        scoped(
            || Some((legacy_id(lua, id)?, bool::from_lua(visible, lua).ok()?)),
            |app, (id, visible)| app.set_visible(id, visible),
        )
    })?;
    mp.set("set_visible", set_vis_fn)
}

#[cfg(test)]
mod tests {
    use mp_runtime::GameApp;
    use mp_schema::ShapeSdf;

    use crate::{ScriptConfig, ScriptVm, with_app_scope};

    #[test]
    fn set_visible_uses_real_visible_component_without_eviction() {
        let scene: mp_schema::Scene = serde_json::from_str(
            r#"{"version":1,"name":"vis","canvas":{"width":64,"height":64},"root_entities":[]}"#,
        )
        .unwrap();
        let mut app = GameApp::from_scene(scene, 1).unwrap();
        let mut ids = Vec::new();
        for _ in 0..320 {
            let (id, _) = app.spawn();
            assert!(app.set_component(id, ShapeSdf::default()));
            ids.push(id);
        }

        let vm = ScriptVm::new(ScriptConfig::default()).expect("vm");
        let module = vm
            .load_module(
                "vis.luau",
                "--!strict\n\
                 return {\n\
                   hide_all = function(count: number)\n\
                     for i = 1, count do mp.set_visible(i, false) end\n\
                   end,\n\
                   show_all = function(count: number)\n\
                     for i = 1, count do mp.set_visible(i, true) end\n\
                   end,\n\
                   is_vis = function(id: number): boolean?\n\
                     return mp.visible(id)\n\
                   end,\n\
                 }\n",
            )
            .expect("load module");
        let hide_all: mlua::Function = module.get("hide_all").unwrap();
        let show_all: mlua::Function = module.get("show_all").unwrap();
        let is_vis: mlua::Function = module.get("is_vis").unwrap();

        with_app_scope(&mut app, || {
            hide_all.call::<()>(ids.len() as u64).unwrap();
            for &id in &ids {
                assert!(!is_vis.call::<bool>(id.0).unwrap());
            }
            show_all.call::<()>(ids.len() as u64).unwrap();
            for &id in &ids {
                assert!(is_vis.call::<bool>(id.0).unwrap());
            }
        });
    }
}
