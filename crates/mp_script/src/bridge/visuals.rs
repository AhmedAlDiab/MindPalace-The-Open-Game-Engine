//! Scoped sprite, shape and script-owned position operations.

use mlua::{Lua, Table, Value};
use mp_runtime::GameApp;

use super::args::{exact_id, nonnegative_seconds, scoped, strict_f32, unit_channel};

pub(super) fn bind_visuals(lua: &Lua, mp: &Table) -> mlua::Result<()> {
    super::stack::bind_frame(lua, mp)?;

    let tint =
        lua.create_function(|_, (id, r, g, b, a): (Value, Value, Value, Value, Value)| {
            scoped(
                || {
                    let rgba = [
                        unit_channel(r)?,
                        unit_channel(g)?,
                        unit_channel(b)?,
                        unit_channel(a)?,
                    ];
                    Some((exact_id(id)?, rgba))
                },
                |app, (id, rgba)| app.set_tint(id, rgba),
            )
        })?;
    mp.set("set_tint", tint)?;

    let tween = lua.create_function(|_, (id, x, y, secs): (Value, Value, Value, Value)| {
        scoped(
            || {
                Some((
                    exact_id(id)?,
                    strict_f32(x)?,
                    strict_f32(y)?,
                    nonnegative_seconds(secs)?,
                ))
            },
            |app, (id, x, y, secs)| app.tween_script_position(id, x, y, secs),
        )
    })?;
    mp.set("tween_pos", tween)?;

    let stop =
        lua.create_function(|_, id: Value| scoped(|| exact_id(id), GameApp::stop_script_tween))?;
    mp.set("stop_tween", stop)
}
