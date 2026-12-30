//! Entity lookup, transform access, runtime prefab spawning and despawning.

use mlua::{FromLua, Lua, Table, Value};
use mp_core::StableId;
use mp_runtime::GameApp;
use mp_schema::Transform;

use super::args::{
    exact_id, legacy_finite_f32, legacy_id, require_scope, scoped, strict_f32, strict_str,
};
use super::{no_scope, with_current_app};

pub(super) fn bind_entities(lua: &Lua, mp: &Table) -> mlua::Result<()> {
    let entity_fn = lua.create_function(|lua, value: Value| {
        require_scope()?;
        if let Some(id) = exact_id(value.clone()) {
            return with_current_app(|app| app.entity(id).map(|_| id.raw())).ok_or_else(no_scope);
        }
        // Unlike the UI bindings, entity lookup also accepts numeric names.
        let Ok(name) = mlua::LuaString::from_lua(value, lua) else {
            return Ok(None);
        };
        let Ok(name) = name.to_str() else {
            return Ok(None);
        };
        with_current_app(|app| app.find_named(&name).map(StableId::raw)).ok_or_else(no_scope)
    })?;
    mp.set("entity", entity_fn)?;

    let pos_fn = lua.create_function(|lua, id: Value| {
        scoped(
            || legacy_id(lua, id),
            |app, id| read_transform(app, id, |tr| (tr.x, tr.y)).unzip(),
        )
    })?;
    mp.set("pos", pos_fn)?;

    let set_pos_fn = lua.create_function(|lua, args: (Value, Value, Value)| {
        scoped(
            || transform_pair(lua, args),
            |app, (id, x, y)| {
                update_transform(app, id, |tr| {
                    tr.x = x;
                    tr.y = y;
                })
            },
        )
    })?;
    mp.set("set_pos", set_pos_fn)?;

    let scale_fn = lua.create_function(|lua, id: Value| {
        scoped(
            || legacy_id(lua, id),
            |app, id| read_transform(app, id, |tr| (tr.scale_x, tr.scale_y)).unzip(),
        )
    })?;
    mp.set("scale", scale_fn)?;

    let set_scale_fn = lua.create_function(|lua, args: (Value, Value, Value)| {
        scoped(
            || transform_pair(lua, args),
            |app, (id, sx, sy)| {
                update_transform(app, id, |tr| {
                    tr.scale_x = sx;
                    tr.scale_y = sy;
                })
            },
        )
    })?;
    mp.set("set_scale", set_scale_fn)?;

    let rot_fn = lua.create_function(|lua, id: Value| {
        scoped(
            || legacy_id(lua, id),
            |app, id| read_transform(app, id, |tr| tr.rot),
        )
    })?;
    mp.set("rot", rot_fn)?;

    let set_rot_fn = lua.create_function(|lua, (id, rot): (Value, Value)| {
        scoped(
            || Some((legacy_id(lua, id)?, legacy_finite_f32(lua, rot)?)),
            |app, (id, rot)| update_transform(app, id, |tr| tr.rot = rot),
        )
    })?;
    mp.set("set_rot", set_rot_fn)?;

    let spawn_fn = lua.create_function(|_, (prefab, x, y): (Value, Value, Value)| {
        scoped(
            || Some((strict_str(&prefab)?, strict_f32(x)?, strict_f32(y)?)),
            |app, (prefab, x, y)| app.try_spawn_prefab(&prefab, x, y).map(StableId::raw),
        )
    })?;
    mp.set("spawn", spawn_fn)?;

    let despawn_fn = lua.create_function(|_, id: Value| {
        scoped(
            || exact_id(id),
            // Do not cancel motion or remove names for a stale handle.
            |app, id| app.entity(id).is_some() && app.despawn(id),
        )
    })?;
    mp.set("despawn", despawn_fn)
}

fn transform_pair(lua: &Lua, (id, x, y): (Value, Value, Value)) -> Option<(StableId, f32, f32)> {
    Some((
        legacy_id(lua, id)?,
        legacy_finite_f32(lua, x)?,
        legacy_finite_f32(lua, y)?,
    ))
}

fn read_transform<R>(app: &GameApp, id: StableId, read: impl FnOnce(&Transform) -> R) -> Option<R> {
    let entity = app.world().entity(id)?;
    let tr = app.world().world().get::<&Transform>(entity).ok()?;
    Some(read(&tr))
}

fn update_transform(app: &mut GameApp, id: StableId, update: impl FnOnce(&mut Transform)) -> bool {
    let Some(entity) = app.world().entity(id) else {
        return false;
    };
    let Ok(mut tr) = app.world_mut().world_mut().get::<&mut Transform>(entity) else {
        return false;
    };
    update(&mut tr);
    true
}
