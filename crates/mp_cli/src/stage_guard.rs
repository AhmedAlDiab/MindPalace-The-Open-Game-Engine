//! Pre-success guard ensuring skipped CLI stages are explicitly declared in JSON output.

use serde_json::Value;

use crate::CliError;

/// Fail closed if any stage in `recorded_skips` is missing `{"skipped": true, "reason": "..."}`
/// under `payload["stages"][stage]` (object or array), `payload[stage]`, or the top-level
/// `payload` itself for single-stage responses.
pub(crate) fn assert_skipped_stages_declared(
    payload: &Value,
    recorded_skips: &[&str],
) -> Result<(), CliError> {
    for stage in recorded_skips {
        let entry = match payload.get("stages") {
            Some(Value::Object(map)) => map.get(*stage),
            Some(Value::Array(items)) => items
                .iter()
                .find(|item| item.get("name").and_then(Value::as_str) == Some(*stage)),
            _ => payload
                .get(*stage)
                .or((recorded_skips.len() == 1).then_some(payload)),
        };
        let declared = entry.is_some_and(|obj| {
            obj.get("skipped").and_then(Value::as_bool) == Some(true)
                && obj
                    .get("reason")
                    .and_then(Value::as_str)
                    .is_some_and(|r| !r.trim().is_empty())
        });
        if !declared {
            return Err(CliError::toolchain(format!(
                "stage `{stage}` was skipped without declaring skipped=true and a non-empty reason"
            )));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn allows_declared_skip_and_rejects_undeclared_across_shapes() {
        // Object map under "stages"
        let ok_obj = json!({
            "ok": true,
            "stages": {
                "cargo": { "skipped": true, "reason": "non-Cargo project" }
            }
        });
        assert!(assert_skipped_stages_declared(&ok_obj, &["cargo"]).is_ok());
        assert!(
            assert_skipped_stages_declared(&json!({ "ok": true, "stages": {} }), &["cargo"])
                .is_err()
        );
        assert!(
            assert_skipped_stages_declared(
                &json!({ "ok": true, "stages": { "cargo": { "skipped": true, "reason": "   " } } }),
                &["cargo"]
            )
            .is_err()
        );

        // Array under "stages"
        let ok_arr = json!({
            "ok": true,
            "stages": [
                { "name": "snap", "skipped": true, "reason": "--skip-snap requested" }
            ]
        });
        assert!(assert_skipped_stages_declared(&ok_arr, &["snap"]).is_ok());
        assert!(assert_skipped_stages_declared(&ok_arr, &["cargo"]).is_err());

        // Named sub-object at top level (e.g. script check / verify)
        let ok_sub = json!({
            "ok": true,
            "luau_analyze": { "skipped": true, "reason": "luau-analyze not installed" }
        });
        assert!(assert_skipped_stages_declared(&ok_sub, &["luau_analyze"]).is_ok());
        let bad_sub = json!({
            "ok": true,
            "luau_analyze": { "skipped": false, "reason": "luau-analyze not installed" }
        });
        assert!(assert_skipped_stages_declared(&bad_sub, &["luau_analyze"]).is_err());

        // Top-level single-stage payload (e.g. verify-levels)
        let ok_top = json!({
            "ok": true,
            "skipped": true,
            "reason": "no compiled solver"
        });
        assert!(assert_skipped_stages_declared(&ok_top, &["verify-levels"]).is_ok());
        let missing_reason = json!({ "ok": true, "skipped": true });
        assert!(assert_skipped_stages_declared(&missing_reason, &["verify-levels"]).is_err());
        let not_skipped = json!({ "ok": true, "skipped": false, "reason": "ran" });
        assert!(assert_skipped_stages_declared(&not_skipped, &["verify-levels"]).is_err());
        // Multi-skip must not fall back to a flat top-level `skipped: true`.
        assert!(assert_skipped_stages_declared(&ok_top, &["a", "b"]).is_err());
    }
}
