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
    mp.set("stop_tween", stop)?;

    let border = lua.create_function(
        |_, (id, r, g, b, a, width): (Value, Value, Value, Value, Value, Value)| {
            scoped(
                || {
                    let rgba = [
                        unit_channel(r)?,
                        unit_channel(g)?,
                        unit_channel(b)?,
                        unit_channel(a)?,
                    ];
                    let w = strict_f32(width)?;
                    if w < 0.0 {
                        return None;
                    }
                    Some((exact_id(id)?, rgba, w))
                },
                |app, (id, rgba, w)| app.set_shape_border(id, rgba, w),
            )
        },
    )?;
    mp.set("set_border", border)?;

    let corner_radius = lua.create_function(|_, (id, radius): (Value, Value)| {
        scoped(
            || {
                let r = strict_f32(radius)?;
                if r < 0.0 {
                    return None;
                }
                Some((exact_id(id)?, r))
            },
            |app, (id, r)| app.set_shape_corner_radius(id, r),
        )
    })?;
    mp.set("set_corner_radius", corner_radius)?;

    let alpha = lua.create_function(|_, (id, a): (Value, Value)| {
        scoped(
            || Some((exact_id(id)?, unit_channel(a)?)),
            |app, (id, a)| app.set_alpha(id, a),
        )
    })?;
    mp.set("set_alpha", alpha)?;

    let pick = lua.create_function(|_, (x, y): (Value, Value)| {
        let Some((px, py)) = strict_f32(x).zip(strict_f32(y)) else {
            return Ok(Value::Nil);
        };
        let hit = super::with_current_app(|app| {
            let mut buf = [mp_core::StableId(0); 1];
            let n = app.hit_test_entities_into(px, py, &mut buf);
            (n > 0).then_some(buf[0].0)
        })
        .flatten();
        Ok(match hit {
            Some(id) => Value::Number(id as f64),
            None => Value::Nil,
        })
    })?;
    mp.set("pick", pick)?;

    let bounds = lua.create_function(|_, id: Value| {
        let Some(sid) = exact_id(id) else {
            return Ok((Value::Nil, Value::Nil, Value::Nil, Value::Nil));
        };
        let rect = super::with_current_app(|app| app.entity_bounds(sid)).flatten();
        Ok(match rect {
            Some([x, y, w, h]) => (
                Value::Number(f64::from(x)),
                Value::Number(f64::from(y)),
                Value::Number(f64::from(w)),
                Value::Number(f64::from(h)),
            ),
            None => (Value::Nil, Value::Nil, Value::Nil, Value::Nil),
        })
    })?;
    mp.set("bounds", bounds)
}
