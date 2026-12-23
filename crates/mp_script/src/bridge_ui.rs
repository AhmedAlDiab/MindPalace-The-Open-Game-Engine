//! Flat UI, visibility, audio, and haptic bindings for the `mp.*` Luau table.

use mlua::{FromLua, Lua, Table, Value};
use mp_platform::HapticPrimitive;
use mp_schema::{NineSlice, ShapeSdf, SpriteRenderer, TextMsdf};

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
                let kind = mlua::String::from_lua(kind, lua).ok()?;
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

    let set_vis_fn = lua.create_function(|lua, (id, visible): (Value, Value)| {
        scoped(
            || Some((legacy_id(lua, id)?, bool::from_lua(visible, lua).ok()?)),
            |app, (id, visible)| {
                let alpha = if visible { 1.0 } else { 0.0 };
                let Some(entity) = app.world().entity(id) else {
                    return false;
                };
                let world = app.world_mut().world_mut();
                let mut hit = false;
                if let Ok(mut s) = world.get::<&mut ShapeSdf>(entity) {
                    s.fill[3] = alpha;
                    hit = true;
                }
                if let Ok(mut s) = world.get::<&mut SpriteRenderer>(entity) {
                    s.color[3] = alpha;
                    hit = true;
                }
                if let Ok(mut s) = world.get::<&mut NineSlice>(entity) {
                    s.color[3] = alpha;
                    hit = true;
                }
                if let Ok(mut s) = world.get::<&mut TextMsdf>(entity) {
                    s.color[3] = alpha;
                    hit = true;
                }
                hit
            },
        )
    })?;
    mp.set("set_visible", set_vis_fn)
}
