//! Deterministic math, scoped or standalone RNG, and scoped clocks.

use std::sync::{Arc, Mutex};

use mlua::{Lua, MultiValue, Table};
use mp_core::{DeterministicRng, sin_cos_rad};
use mp_runtime::GameApp;

use super::{no_scope, with_current_app};

pub(super) fn bind_math_rng_clock(
    lua: &Lua,
    mp: &Table,
    standalone_rng: Arc<Mutex<DeterministicRng>>,
) -> mlua::Result<()> {
    let sin_fn = lua.create_function(|_, rad: f32| Ok(sin_cos_rad(rad).0))?;
    mp.set("sin", sin_fn)?;

    let cos_fn = lua.create_function(|_, rad: f32| Ok(sin_cos_rad(rad).1))?;
    mp.set("cos", cos_fn)?;

    let rng_ref = Arc::clone(&standalone_rng);
    let rng_fn = lua.create_function(move |_, ()| {
        if let Some(val) = with_current_app(|app| app.rng_mut().next_f32()) {
            return Ok(val);
        }
        let val = rng_ref
            .lock()
            .map_err(|_| mlua::Error::RuntimeError("rng lock poisoned".to_owned()))?
            .next_f32();
        Ok(val)
    })?;
    mp.set("rng", rng_fn)?;

    let rng_range_fn = lua.create_function(move |_, (min, max): (i64, i64)| {
        if max < min {
            return Ok(min);
        }
        let raw = match with_current_app(|app| app.rng_mut().next_u64()) {
            Some(v) => v,
            None => standalone_rng
                .lock()
                .map_err(|_| mlua::Error::RuntimeError("rng lock poisoned".to_owned()))?
                .next_u64(),
        };
        Ok(rng_range_sample(min, max, raw))
    })?;
    mp.set("rng_range", rng_range_fn)?;

    let tick_fn = lua.create_function(|_, args| clock(args, GameApp::tick))?;
    mp.set("tick", tick_fn)?;

    let dt_fn = lua.create_function(|_, args| clock(args, GameApp::world_dt))?;
    mp.set("dt", dt_fn)?;

    let utc_fn = lua.create_function(|_, args| clock(args, GameApp::utc_timestamp_secs))?;
    mp.set("utc_secs", utc_fn)
}

fn rng_range_sample(min: i64, max: i64, raw: u64) -> i64 {
    if max <= min {
        return min;
    }
    let span = (max as i128 - min as i128) as u128 + 1;
    let offset = if span > u64::MAX as u128 {
        raw as u128
    } else {
        raw as u128 % span
    };
    (min as i128 + offset as i128) as i64
}

// Only clocks need exact arity: even a single explicit nil is an error.
fn clock<R>(args: MultiValue, read: impl FnOnce(&GameApp) -> R) -> mlua::Result<R> {
    with_current_app(|app| {
        if !args.is_empty() {
            return Err(mlua::Error::RuntimeError(
                "expected no arguments".to_owned(),
            ));
        }
        Ok(read(app))
    })
    .ok_or_else(no_scope)?
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    #[test]
    fn rng_range_spans_full_i64_range_without_overflow() {
        assert_eq!(rng_range_sample(i64::MIN, i64::MAX, 0), i64::MIN);
        assert_eq!(rng_range_sample(i64::MIN, i64::MAX, u64::MAX), i64::MAX);
        assert_eq!(rng_range_sample(7, 7, 12345), 7);
        assert_eq!(rng_range_sample(10, 5, 12345), 10);

        let mut rng = DeterministicRng::new(42);
        let values: BTreeSet<i64> = (0..16)
            .map(|_| rng_range_sample(i64::MIN, i64::MAX, rng.next_u64()))
            .collect();
        assert!(values.len() > 8, "expected varied samples, got {values:?}");
    }
}
