//! Flat UI, visibility, SFX, and haptic bindings for the `mp.*` Luau table.

use mlua::{Lua, MultiValue, Table, Value};
use mp_audio::ClipId;
use mp_core::StableId;
use mp_platform::HapticPrimitive;
use mp_schema::{NineSlice, ShapeSdf, SpriteRenderer, TextMsdf};

use crate::bridge::{next_arg, no_scope, with_current_app};
use crate::{ScriptError, map_mlua_error};

/// Install `mp.visible`, `mp.set_visible`, `mp.ui_text`, `mp.ui_visible`, `mp.play_sfx`, and `mp.haptic`.
pub fn install_ui_bridge(lua: &Lua, mp: &Table) -> Result<(), ScriptError> {
    bind_visibility(lua, mp)?;

    let ui_text_fn = lua
        .create_function(|_lua, args: MultiValue| {
            with_current_app(|app| {
                let mut args = args.into_iter();
                let (Some(name), Some(text)) =
                    (next_strict_string(&mut args), next_strict_string(&mut args))
                else {
                    return false;
                };
                let (Ok(name), Ok(text)) = (name.to_str(), text.to_str()) else {
                    return false;
                };
                app.ui_set_label(&name, &text)
            })
            .ok_or_else(no_scope)
        })
        .map_err(|err| map_mlua_error(err, "<bridge_ui>"))?;
    mp.set("ui_text", ui_text_fn)
        .map_err(|err| map_mlua_error(err, "<bridge_ui>"))?;

    let ui_vis_fn = lua
        .create_function(|lua, args: MultiValue| {
            with_current_app(|app| {
                let mut args = args.into_iter();
                let (Some(name), Some(visible)) = (
                    next_strict_string(&mut args),
                    next_arg::<bool>(lua, &mut args),
                ) else {
                    return false;
                };
                let Ok(name) = name.to_str() else {
                    return false;
                };
                app.ui_set_visible(&name, visible)
            })
            .ok_or_else(no_scope)
        })
        .map_err(|err| map_mlua_error(err, "<bridge_ui>"))?;
    mp.set("ui_visible", ui_vis_fn)
        .map_err(|err| map_mlua_error(err, "<bridge_ui>"))?;

    let play_sfx_fn = lua
        .create_function(|lua, args: MultiValue| {
            with_current_app(|app| {
                let mut args = args.into_iter();
                let (Some(clip_id), Some(gain)) = (
                    next_arg::<u32>(lua, &mut args),
                    next_arg::<Option<f32>>(lua, &mut args),
                ) else {
                    return false;
                };
                let g = gain.unwrap_or(1.0);
                if !g.is_finite() {
                    return false;
                }
                let clamped = g.clamp(0.0, 2.0);
                app.audio_mut()
                    .is_some_and(|audio| audio.play(ClipId(clip_id), clamped).is_ok())
            })
            .ok_or_else(no_scope)
        })
        .map_err(|err| map_mlua_error(err, "<bridge_ui>"))?;
    mp.set("play_sfx", play_sfx_fn)
        .map_err(|err| map_mlua_error(err, "<bridge_ui>"))?;

    let haptic_fn = lua
        .create_function(|lua, args: MultiValue| {
            with_current_app(|app| {
                let mut args = args.into_iter();
                let Some(kind) = next_arg::<mlua::String>(lua, &mut args) else {
                    return false;
                };
                let Ok(kind) = kind.to_str() else {
                    return false;
                };
                let primitive = match &*kind {
                    "tick" => HapticPrimitive::Tick,
                    "click" => HapticPrimitive::Click,
                    "low_tick" => HapticPrimitive::LowTick,
                    "thud" => HapticPrimitive::Thud,
                    "heavy_impact" => HapticPrimitive::HeavyImpact,
                    _ => return false,
                };
                app.request_haptic((primitive, 1.0))
            })
            .ok_or_else(no_scope)
        })
        .map_err(|err| map_mlua_error(err, "<bridge_ui>"))?;
    mp.set("haptic", haptic_fn)
        .map_err(|err| map_mlua_error(err, "<bridge_ui>"))?;

    Ok(())
}

/// Extract a Luau string without coercing numbers or other types.
fn next_strict_string(args: &mut impl Iterator<Item = Value>) -> Option<mlua::String> {
    match args.next()? {
        Value::String(s) => Some(s),
        _ => None,
    }
}

fn bind_visibility(lua: &Lua, mp: &Table) -> Result<(), ScriptError> {
    let vis_fn = lua
        .create_function(|lua, args: MultiValue| {
            let res = with_current_app(|app| {
                let mut args = args.into_iter();
                let id = next_arg::<u64>(lua, &mut args)?;
                let entity = app.world().entity(StableId(id))?;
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
            })
            .ok_or_else(no_scope)?;
            Ok(res)
        })
        .map_err(|err| map_mlua_error(err, "<bridge_ui>"))?;
    mp.set("visible", vis_fn)
        .map_err(|err| map_mlua_error(err, "<bridge_ui>"))?;

    let set_vis_fn = lua
        .create_function(|lua, args: MultiValue| {
            with_current_app(|app| {
                let mut args = args.into_iter();
                let (Some(id), Some(visible)) = (
                    next_arg::<u64>(lua, &mut args),
                    next_arg::<bool>(lua, &mut args),
                ) else {
                    return false;
                };
                let alpha = if visible { 1.0 } else { 0.0 };
                let Some(entity) = app.world().entity(StableId(id)) else {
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
            })
            .ok_or_else(no_scope)
        })
        .map_err(|err| map_mlua_error(err, "<bridge_ui>"))?;
    mp.set("set_visible", set_vis_fn)
        .map_err(|err| map_mlua_error(err, "<bridge_ui>"))?;

    Ok(())
}
