//! Pre-success guard ensuring skipped CLI stages are explicitly declared in JSON output.

use serde_json::Value;

use crate::CliError;

/// Fail closed if any stage in `recorded_skips` is missing `{"skipped": true, "reason": "..."}`
/// under `payload["stages"][stage]` (or at the top level for single-stage payloads).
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
            _ => payload.get(*stage),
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
    fn allows_declared_skip_and_rejects_undeclared() {
        let ok_payload = json!({
            "ok": true,
            "stages": {
                "cargo": { "skipped": true, "reason": "non-Cargo project" }
            }
        });
        assert!(assert_skipped_stages_declared(&ok_payload, &["cargo"]).is_ok());

        let bad_payload = json!({ "ok": true, "stages": {} });
        assert!(assert_skipped_stages_declared(&bad_payload, &["cargo"]).is_err());

        let empty_reason = json!({
            "ok": true,
            "stages": { "cargo": { "skipped": true, "reason": "   " } }
        });
        assert!(assert_skipped_stages_declared(&empty_reason, &["cargo"]).is_err());
    }
}
