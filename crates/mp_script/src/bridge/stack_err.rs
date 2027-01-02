//! Distinct error classification and formatting for stack-based `mp.*` bridge callbacks.

use std::ffi::CString;
use std::sync::Arc;

/// Return `true` only when `err` explicitly signals an unscoped callback invocation.
pub(super) fn is_no_scope(err: &mlua::Error) -> bool {
    match err {
        mlua::Error::RuntimeError(msg) => msg == "MP_SCRIPT_NO_SCOPE",
        _ => false,
    }
}

/// Construct a typed argument error naming both the verb and argument.
#[cfg_attr(not(test), allow(dead_code))]
pub(super) fn bad_arg(verb: &str, arg: &str, detail: &str) -> mlua::Error {
    mlua::Error::BadArgument {
        to: Some(verb.to_owned()),
        pos: 0,
        name: Some(arg.to_owned()),
        cause: Arc::new(mlua::Error::RuntimeError(detail.to_owned())),
    }
}

/// Format a bridge error into a NUL-free `CString`, keeping `MP_SCRIPT_NO_SCOPE`
/// strictly for genuinely unscoped calls.
pub(super) fn format_error(verb: &str, err: &mlua::Error) -> CString {
    if is_no_scope(err) {
        return c"MP_SCRIPT_NO_SCOPE".to_owned();
    }
    let raw = match err {
        mlua::Error::BadArgument {
            name, pos, cause, ..
        } => {
            let arg_label = name
                .as_deref()
                .map(str::to_owned)
                .unwrap_or_else(|| format!("arg#{pos}"));
            format!("MP_SCRIPT_BAD_ARG: mp.{verb}({arg_label}): {cause}")
        }
        other => format!("MP_SCRIPT_BRIDGE_ERROR: mp.{verb}: {other}"),
    };
    let clean = raw.replace('\0', "?");
    CString::new(clean).unwrap_or_else(|_| c"MP_SCRIPT_BRIDGE_ERROR".to_owned())
}

/// Copy `error` to a plain stack buffer, drop the `CString`, and raise via `lua_error`.
///
/// Ensures no Rust `Drop` value stays live across `lua_pushlstring` (which can throw on OOM)
/// or `lua_error`.
///
/// # Safety
/// `state` must be the active Luau state for the current C callback invocation.
pub(super) unsafe fn raise_cstring_error(state: *mut mlua::ffi::lua_State, error: CString) -> ! {
    let mut buf = [0u8; 256];
    let raw = error.as_bytes();
    let len = raw.len().min(buf.len());
    buf[..len].copy_from_slice(&raw[..len]);
    drop(error);
    // SAFETY: `buf` is a plain `Copy` stack array; no `Drop` locals remain live.
    unsafe {
        mlua::ffi::lua_pushlstring(state, buf.as_ptr().cast(), len);
        mlua::ffi::lua_error(state);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_scope_is_reserved_strictly_for_unscoped_calls() {
        let unscoped = mlua::Error::RuntimeError("MP_SCRIPT_NO_SCOPE".to_owned());
        assert!(is_no_scope(&unscoped));
        assert_eq!(
            format_error("ui_text", &unscoped).to_str().unwrap(),
            "MP_SCRIPT_NO_SCOPE"
        );

        let arg_err = bad_arg("ui_text", "name", "expected non-empty UTF-8 string");
        assert!(!is_no_scope(&arg_err));
        let formatted = format_error("ui_text", &arg_err).into_string().unwrap();
        assert!(!formatted.contains("MP_SCRIPT_NO_SCOPE"), "{formatted}");
        assert!(formatted.contains("mp.ui_text(name)"), "{formatted}");
        assert!(
            formatted.contains("expected non-empty UTF-8 string"),
            "{formatted}"
        );

        let other = mlua::Error::RuntimeError("boom\0detail".to_owned());
        assert!(!is_no_scope(&other));
        let other_fmt = format_error("storage_get", &other).into_string().unwrap();
        assert!(!other_fmt.contains("MP_SCRIPT_NO_SCOPE"), "{other_fmt}");
        assert!(other_fmt.contains("mp.storage_get"), "{other_fmt}");
        assert!(other_fmt.contains("boom?detail"), "{other_fmt}");
    }
}
