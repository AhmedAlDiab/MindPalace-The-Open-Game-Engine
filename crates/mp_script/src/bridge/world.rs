//! Scoped camera and live tilemap callbacks for the flat `mp.*` table.

use mlua::{Lua, Table, Value};
use mp_core::StableId;
use mp_runtime::{CameraFollow, GameApp};
use mp_schema::Tilemap;

use super::args::{
    exact_id, exact_index, printable_ascii, scoped, strict_f32, strict_finite_f64, strict_str,
    unit_channel,
};

pub(super) fn bind_world(lua: &Lua, mp: &Table) -> mlua::Result<()> {
    let set_position = lua.create_function(|_, (x, y): (Value, Value)| {
        scoped(
            || Some([strict_f32(x)?, strict_f32(y)?]),
            |app, position| {
                let rig = app.camera_rig_mut();
                rig.set_follow(None);
                rig.set_position(position);
                true
            },
        )
    })?;
    mp.set("camera_set_position", set_position)?;

    let follow = lua.create_function(|_, id: Value| {
        scoped(
            || exact_id(id),
            |app, id| {
                if !app
                    .world_transform(id)
                    .is_some_and(|target| target.x.is_finite() && target.y.is_finite())
                {
                    return false;
                }
                app.camera_rig_mut()
                    .set_follow(Some(CameraFollow::Entity(id)));
                true
            },
        )
    })?;
    mp.set("camera_follow", follow)?;

    let set_zoom = lua.create_function(|_, value: Value| {
        scoped(
            || strict_finite_f64(value),
            |app, zoom| {
                let limits = app.camera_rig().zoom_limits();
                if !(zoom >= f64::from(limits[0]) && zoom <= f64::from(limits[1])) {
                    return false;
                }
                let zoom = zoom as f32;
                if !zoom.is_finite() {
                    return false;
                }
                app.camera_rig_mut().set_zoom(zoom);
                true
            },
        )
    })?;
    mp.set("camera_set_zoom", set_zoom)?;

    let shake = lua.create_function(|_, value: Value| {
        scoped(
            || unit_channel(value),
            |app, amount| {
                app.camera_rig_mut().add_trauma(amount);
                true
            },
        )
    })?;
    mp.set("camera_shake", shake)?;

    let tile_get = lua.create_function(|_, (id, col, row): (Value, Value, Value)| {
        scoped(
            || Some((exact_id(id)?, exact_index(col)?, exact_index(row)?)),
            |app, (id, col, row)| {
                let tilemap = app.world().get::<&Tilemap>(id).ok()?;
                read_tile(&tilemap, col, row)
            },
        )
    })?;
    mp.set("tile_get", tile_get)?;

    let tile_set =
        lua.create_function(|_, (id, col, row, ascii): (Value, Value, Value, Value)| {
            scoped(
                || {
                    Some((
                        exact_id(id)?,
                        exact_index(col)?,
                        exact_index(row)?,
                        printable_ascii(ascii)?,
                    ))
                },
                |app, (id, col, row, ascii)| set_tile(app, id, col, row, ascii),
            )
        })?;
    mp.set("tile_set", tile_set)?;

    let legend_add =
        lua.create_function(|_, (id, ch, frame, solid): (Value, Value, Value, Value)| {
            scoped(
                || {
                    let id = exact_id(id)?;
                    let ch = char::from(printable_ascii(ch)?);
                    let frame = if matches!(&frame, Value::Nil) {
                        None
                    } else {
                        Some(strict_str(&frame)?)
                    };
                    let Value::Boolean(solid) = solid else {
                        return None;
                    };
                    Some((id, ch, frame, solid))
                },
                |app, (id, ch, frame, solid)| {
                    app.tilemap_set_legend(id, ch, frame.map(|s| String::from(&*s)), solid)
                },
            )
        })?;
    mp.set("legend_add", legend_add)
}

fn valid_tile(tilemap: &Tilemap, byte: u8) -> bool {
    if !(0x20..=0x7e).contains(&byte) {
        return false;
    }
    let bytes = [byte];
    let Ok(key) = std::str::from_utf8(&bytes) else {
        return false;
    };
    tilemap.legend.contains_key(key) || byte == b' ' || byte == b'.'
}

fn read_tile(tilemap: &Tilemap, col: usize, row: usize) -> Option<u8> {
    let bytes = tilemap.rows.get(row)?.as_bytes();
    let end = col.checked_add(1)?;
    let cell = tilemap.rows.get(row)?.get(col..end)?;
    if cell.len() != 1 {
        return None;
    }
    let byte = *bytes.get(col)?;
    valid_tile(tilemap, byte).then_some(byte)
}

fn set_tile(app: &mut GameApp, id: StableId, col: usize, row: usize, byte: u8) -> bool {
    let replacement = [byte];
    let Ok(replacement) = std::str::from_utf8(&replacement) else {
        return false;
    };
    let Ok(mut tilemap) = app.world_mut().get::<&mut Tilemap>(id) else {
        return false;
    };
    if !valid_tile(&tilemap, byte) {
        return false;
    }
    let Some(end) = col.checked_add(1) else {
        return false;
    };
    let Some(row_text) = tilemap.rows.get_mut(row) else {
        return false;
    };
    let Some(cell) = row_text.get(col..end) else {
        return false;
    };
    if cell.len() != 1 {
        return false;
    }
    row_text.replace_range(col..end, replacement);
    true
}
