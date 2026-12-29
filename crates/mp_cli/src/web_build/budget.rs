//! Fail-closed raw and gzip `-9` web bundle byte ceilings.

use serde_json::{Map, Value, json};

use super::error::{ErrorClass, Failure};
use super::gzip;

/// Standing gate raw WASM ceiling for scriptless web builds (`8 MiB`).
pub(crate) const SCRIPTLESS_RAW_LIMIT: u64 = 8 * 1024 * 1024;
/// Standing gate gzip `-9` WASM ceiling for scriptless web builds (`3 MiB`).
pub(crate) const SCRIPTLESS_GZIP_LIMIT: u64 = 3 * 1024 * 1024;
/// Standing gate raw WASM ceiling for Luau-scripted web builds (`10 MiB`).
pub(crate) const SCRIPTED_RAW_LIMIT: u64 = 10 * 1024 * 1024;
/// Standing gate gzip `-9` WASM ceiling for Luau-scripted web builds (`4 MiB`).
pub(crate) const SCRIPTED_GZIP_LIMIT: u64 = 4 * 1024 * 1024;

/// Measured WASM byte counts and applicable Standing Gate ceilings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WebBudget {
    pub(crate) raw_bytes: u64,
    pub(crate) gzip_bytes: u64,
    pub(crate) raw_limit: u64,
    pub(crate) gzip_limit: u64,
}

impl WebBudget {
    /// Return `(raw_limit, gzip_limit)` for scriptless or scripted builds.
    pub(crate) const fn limits(scripting: bool) -> (u64, u64) {
        if scripting {
            (SCRIPTED_RAW_LIMIT, SCRIPTED_GZIP_LIMIT)
        } else {
            (SCRIPTLESS_RAW_LIMIT, SCRIPTLESS_GZIP_LIMIT)
        }
    }

    /// Measure raw and deterministic RFC 1952 gzip byte sizes of `wasm_bytes`.
    pub(crate) fn measure(wasm_bytes: &[u8], scripting: bool) -> Self {
        let (raw_limit, gzip_limit) = Self::limits(scripting);
        Self {
            raw_bytes: wasm_bytes.len() as u64,
            gzip_bytes: gzip::compress(wasm_bytes).len() as u64,
            raw_limit,
            gzip_limit,
        }
    }

    /// Enforce raw and gzip ceilings, returning exit-3 `ErrorClass::Budget` on overrun.
    pub(crate) fn enforce(self, scripting: bool) -> Result<(), Failure> {
        let profile_kind = if scripting { "scripted" } else { "scriptless" };
        let violation = if self.raw_bytes > self.raw_limit {
            Some(("raw", self.raw_bytes, self.raw_limit))
        } else if self.gzip_bytes > self.gzip_limit {
            Some(("gzip", self.gzip_bytes, self.gzip_limit))
        } else {
            None
        };
        let Some((kind, measured, limit)) = violation else {
            return Ok(());
        };
        let mut extra = Map::new();
        extra.insert("violated".to_owned(), json!(kind));
        extra.insert("raw_bytes".to_owned(), json!(self.raw_bytes));
        extra.insert("gzip_bytes".to_owned(), json!(self.gzip_bytes));
        extra.insert("raw_limit".to_owned(), json!(self.raw_limit));
        extra.insert("gzip_limit".to_owned(), json!(self.gzip_limit));
        let msg = format!(
            "{profile_kind} web bundle {kind} wasm size ({measured} B) exceeds ceiling ({limit} B)"
        );
        Err(Failure::new(ErrorClass::Budget, msg).with_extra(extra))
    }

    /// Insert measured budget fields into a JSON object.
    pub(crate) fn write_json(self, payload: &mut Value) {
        payload["raw_bytes"] = json!(self.raw_bytes);
        payload["gzip_bytes"] = json!(self.gzip_bytes);
        payload["raw_limit"] = json!(self.raw_limit);
        payload["gzip_limit"] = json!(self.gzip_limit);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enforce_checks_raw_and_gzip_for_scriptless_and_scripted() {
        let ok = WebBudget {
            raw_bytes: 100,
            gzip_bytes: 50,
            raw_limit: SCRIPTLESS_RAW_LIMIT,
            gzip_limit: SCRIPTLESS_GZIP_LIMIT,
        };
        assert!(ok.enforce(false).is_ok());
        let err = WebBudget {
            raw_bytes: SCRIPTLESS_RAW_LIMIT + 1,
            gzip_bytes: 100,
            ..ok
        }
        .enforce(false)
        .unwrap_err();
        assert_eq!(err.class, ErrorClass::Budget);
        assert_eq!(err.class.exit_code(), 3);
        assert!(err.message.contains("raw"));
        let err2 = WebBudget {
            raw_bytes: SCRIPTLESS_RAW_LIMIT,
            gzip_bytes: SCRIPTLESS_GZIP_LIMIT + 1,
            ..ok
        }
        .enforce(false)
        .unwrap_err();
        assert_eq!(err2.class, ErrorClass::Budget);
        assert!(err2.message.contains("gzip"));
        assert_eq!(
            WebBudget::limits(true),
            (SCRIPTED_RAW_LIMIT, SCRIPTED_GZIP_LIMIT)
        );
    }
}
