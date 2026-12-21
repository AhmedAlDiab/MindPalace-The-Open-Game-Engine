//! Flat UI, visibility, SFX, and haptic bindings for the `mp.*` Luau table.

use mlua::{Lua, Table};
use mp_audio::ClipId;
use mp_core::StableId;
use mp_platform::HapticPrimitive;
use mp_schema::{NineSlice, ShapeSdf, SpriteRenderer, TextMsdf};

use crate::bridge::with_current_app;
use crate::{ScriptError, map_mlua_error};

/// Install `mp.visible`, `mp.set_visible`, `mp.ui_text`, `mp.ui_visible`, `mp.play_sfx`, and `mp.haptic`.
pub fn install_ui_bridge(lua: &Lua, mp: &Table) -> Result<(), ScriptError> {
    bind_visibility(lua, mp)?;

    let ui_text_fn = lua
        .create_function(|_, (name, text): (mlua::String, mlua::String)| {
            let (Ok(name), Ok(text)) = (name.to_str(), text.to_str()) else {
                return Ok(false);
            };
            Ok(with_current_app(|app| app.ui_set_label(&name, &text)).unwrap_or(false))
        })
        .map_err(|err| map_mlua_error(err, "<bridge_ui>"))?;
    mp.set("ui_text", ui_text_fn)
        .map_err(|err| map_mlua_error(err, "<bridge_ui>"))?;

    let ui_vis_fn = lua
        .create_function(|_, (name, visible): (mlua::String, bool)| {
            let Ok(name) = name.to_str() else {
                return Ok(false);
            };
            Ok(with_current_app(|app| app.ui_set_visible(&name, visible)).unwrap_or(false))
        })
        .map_err(|err| map_mlua_error(err, "<bridge_ui>"))?;
    mp.set("ui_visible", ui_vis_fn)
        .map_err(|err| map_mlua_error(err, "<bridge_ui>"))?;

    let play_sfx_fn = lua
        .create_function(|_, (clip_id, gain): (u32, Option<f32>)| {
            let g = gain.unwrap_or(1.0);
            if !g.is_finite() {
                return Ok(false);
            }
            let clamped = g.clamp(0.0, 2.0);
            Ok(with_current_app(|app| {
                app.audio_mut()
                    .is_some_and(|audio| audio.play(ClipId(clip_id), clamped).is_ok())
            })
            .unwrap_or(false))
        })
        .map_err(|err| map_mlua_error(err, "<bridge_ui>"))?;
    mp.set("play_sfx", play_sfx_fn)
        .map_err(|err| map_mlua_error(err, "<bridge_ui>"))?;

    let haptic_fn = lua
        .create_function(|_, kind: mlua::String| {
            let Ok(kind) = kind.to_str() else {
                return Ok(false);
            };
            let primitive = match &*kind {
                "tick" => HapticPrimitive::Tick,
                "click" => HapticPrimitive::Click,
                "low_tick" => HapticPrimitive::LowTick,
                "thud" => HapticPrimitive::Thud,
                "heavy_impact" => HapticPrimitive::HeavyImpact,
                _ => return Ok(false),
            };
            Ok(with_current_app(|app| app.request_haptic((primitive, 1.0))).unwrap_or(false))
        })
        .map_err(|err| map_mlua_error(err, "<bridge_ui>"))?;
    mp.set("haptic", haptic_fn)
        .map_err(|err| map_mlua_error(err, "<bridge_ui>"))?;

    Ok(())
}

fn bind_visibility(lua: &Lua, mp: &Table) -> Result<(), ScriptError> {
    let vis_fn = lua
        .create_function(|_, id: u64| {
            let res = with_current_app(|app| {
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
            .flatten();
            Ok(res)
        })
        .map_err(|err| map_mlua_error(err, "<bridge_ui>"))?;
    mp.set("visible", vis_fn)
        .map_err(|err| map_mlua_error(err, "<bridge_ui>"))?;

    let set_vis_fn = lua
        .create_function(|_, (id, visible): (u64, bool)| {
            let alpha = if visible { 1.0 } else { 0.0 };
            Ok(with_current_app(|app| {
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
            .unwrap_or(false))
        })
        .map_err(|err| map_mlua_error(err, "<bridge_ui>"))?;
    mp.set("set_visible", set_vis_fn)
        .map_err(|err| map_mlua_error(err, "<bridge_ui>"))?;

    Ok(())
}
