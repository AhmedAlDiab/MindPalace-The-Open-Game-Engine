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
    pub(crate) fn enforce(
        self,
        scripting: bool,
        asset_sizes: &[(String, u64)],
    ) -> Result<(), Failure> {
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
        let top = top_largest_assets(asset_sizes, 3);
        let top_json: Vec<Value> = top
            .iter()
            .map(|(path, bytes)| json!({ "path": path, "bytes": bytes }))
            .collect();
        let mut extra = Map::new();
        extra.insert("violated".to_owned(), json!(kind));
        extra.insert("raw_bytes".to_owned(), json!(self.raw_bytes));
        extra.insert("gzip_bytes".to_owned(), json!(self.gzip_bytes));
        extra.insert("raw_limit".to_owned(), json!(self.raw_limit));
        extra.insert("gzip_limit".to_owned(), json!(self.gzip_limit));
        if !top_json.is_empty() {
            extra.insert("largest_assets".to_owned(), json!(top_json));
            extra.insert(
                "warnings".to_owned(),
                json!([largest_assets_warning(&top, "budget ceiling exceeded")]),
            );
        }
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

/// Return up to `limit` assets sorted descending by byte size (tie-broken by path).
pub(crate) fn top_largest_assets(
    asset_sizes: &[(String, u64)],
    limit: usize,
) -> Vec<(String, u64)> {
    let mut sorted: Vec<(String, u64)> = asset_sizes.to_vec();
    sorted.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    sorted.truncate(limit);
    sorted
}

/// Build a structured warning listing the top largest runtime assets.
pub(crate) fn largest_assets_warning(top: &[(String, u64)], reason: &str) -> Value {
    let summary: Vec<String> = top.iter().map(|(p, b)| format!("{p} ({b} B)")).collect();
    let top_assets: Vec<Value> = top
        .iter()
        .map(|(path, bytes)| json!({ "path": path, "bytes": bytes }))
        .collect();
    json!({
        "code": "LARGE_ASSET_PAYLOAD",
        "message": format!("{reason}; largest assets: {}", summary.join(", ")),
        "top_assets": top_assets,
    })
}

/// Emit structured largest-asset warnings when total payload exceeds 75% of the active
/// ceiling or on `--playable` builds.
pub(crate) fn budget_warnings(
    asset_sizes: &[(String, u64)],
    bundle_bytes: u64,
    web_budget: WebBudget,
    playable_max_bytes: Option<u64>,
    storage_bytes: u64,
    max_storage_bytes: u64,
) -> Vec<Value> {
    if asset_sizes.is_empty() {
        return Vec::new();
    }
    let playable_near = playable_max_bytes.is_some();
    let raw_near = web_budget.raw_bytes.saturating_mul(4) > web_budget.raw_limit.saturating_mul(3);
    let gzip_near =
        web_budget.gzip_bytes.saturating_mul(4) > web_budget.gzip_limit.saturating_mul(3);
    let assets_near = storage_bytes.saturating_mul(4) > max_storage_bytes.saturating_mul(3);
    let reason = if playable_near {
        if let Some(limit) = playable_max_bytes
            && bundle_bytes.saturating_mul(4) > limit.saturating_mul(3)
        {
            "playable bundle exceeds 75% of max_bytes ceiling"
        } else {
            "playable bundle runtime asset summary"
        }
    } else if raw_near || gzip_near || assets_near {
        "web bundle exceeds 75% of active size ceiling"
    } else {
        return Vec::new();
    };
    let top = top_largest_assets(asset_sizes, 3);
    vec![largest_assets_warning(&top, reason)]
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
        assert!(ok.enforce(false, &[]).is_ok());
        let err = WebBudget {
            raw_bytes: SCRIPTLESS_RAW_LIMIT + 1,
            gzip_bytes: 100,
            ..ok
        }
        .enforce(false, &[("assets/big.rgba".to_owned(), 500)])
        .unwrap_err();
        assert_eq!(err.class, ErrorClass::Budget);
        assert_eq!(err.class.exit_code(), 3);
        assert!(err.message.contains("raw"));
        assert!(err.extra.expect("extra").contains_key("warnings"));
        let err2 = WebBudget {
            raw_bytes: SCRIPTLESS_RAW_LIMIT,
            gzip_bytes: SCRIPTLESS_GZIP_LIMIT + 1,
            ..ok
        }
        .enforce(false, &[])
        .unwrap_err();
        assert_eq!(err2.class, ErrorClass::Budget);
        assert!(err2.message.contains("gzip"));
        assert_eq!(
            WebBudget::limits(true),
            (SCRIPTED_RAW_LIMIT, SCRIPTED_GZIP_LIMIT)
        );
        let top = top_largest_assets(
            &[
                ("a".to_owned(), 10),
                ("b".to_owned(), 50),
                ("c".to_owned(), 30),
                ("d".to_owned(), 50),
            ],
            3,
        );
        assert_eq!(
            top,
            vec![
                ("b".to_owned(), 50),
                ("d".to_owned(), 50),
                ("c".to_owned(), 30),
            ]
        );
    }
}
