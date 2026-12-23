//! Scope-first validation for callbacks that receive raw values or fixed tuples.

use mlua::{FromLua, Lua, Value};
use mp_core::StableId;
use mp_runtime::GameApp;

use super::{ACTIVE_APP, no_scope, with_current_app};

pub(super) fn require_scope() -> mlua::Result<()> {
    if ACTIVE_APP.with(|slot| slot.get().is_null()) {
        return Err(no_scope());
    }
    Ok(())
}

/// Parse before borrowing the app. Invalid input returns the callback's usual
/// miss: `false`, `None`, or a pair of `None`s. Only host work belongs in `apply`.
pub(crate) fn scoped<A, R: Default>(
    parse: impl FnOnce() -> Option<A>,
    apply: impl FnOnce(&mut GameApp, A) -> R,
) -> mlua::Result<R> {
    require_scope()?;
    let Some(args) = parse() else {
        return Ok(R::default());
    };
    with_current_app(|app| apply(app, args)).ok_or_else(no_scope)
}

// Existing bindings accept mlua's numeric coercions. Do not use these parsers
// for APIs requiring exact handles or strictly numeric input.
pub(crate) fn legacy_id(lua: &Lua, value: Value) -> Option<StableId> {
    u64::from_lua(value, lua).ok().map(StableId)
}

pub(crate) fn legacy_finite_f32(lua: &Lua, value: Value) -> Option<f32> {
    f32::from_lua(value, lua).ok().filter(|n| n.is_finite())
}

fn strict_number(value: Value) -> Option<f64> {
    match value {
        Value::Integer(n) => Some(n as f64),
        Value::Number(n) => Some(n),
        _ => None,
    }
}

pub(super) fn strict_finite_f64(value: Value) -> Option<f64> {
    let n = strict_number(value)?;
    n.is_finite().then_some(n)
}

pub(super) fn strict_f32(value: Value) -> Option<f32> {
    let n = strict_finite_f64(value)? as f32;
    n.is_finite().then_some(n)
}

// Check bounds before narrowing: out-of-range numbers can round to 0 or 1.
pub(super) fn unit_channel(value: Value) -> Option<f32> {
    let n = strict_number(value)?;
    (0.0..=1.0).contains(&n).then_some(n as f32)
}

pub(super) fn nonnegative_seconds(value: Value) -> Option<f32> {
    let n = strict_number(value)?;
    (n >= 0.0 && (n as f32).is_finite()).then_some(n as f32)
}

/// Reject coercions, fractions and numbers outside Luau's safe integer range.
pub(super) fn exact_id(value: Value) -> Option<StableId> {
    let n = strict_number(value)?;
    if !(0.0..=GameApp::MAX_EXACT_SCRIPT_ID as f64).contains(&n) || n.fract() != 0.0 {
        return None;
    }
    Some(StableId(n as u64))
}

pub(super) fn exact_index(value: Value) -> Option<usize> {
    usize::try_from(exact_id(value)?.0).ok()
}

pub(super) fn printable_ascii(value: Value) -> Option<u8> {
    let n = strict_number(value)?;
    ((32.0..=126.0).contains(&n) && n.fract() == 0.0).then_some(n as u8)
}

pub(crate) fn strict_str(value: &Value) -> Option<mlua::BorrowedStr<'_>> {
    let Value::String(text) = value else {
        return None;
    };
    text.to_str().ok()
}
