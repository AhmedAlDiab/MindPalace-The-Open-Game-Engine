//! Budget tests, kept in their own file to keep `json_budget.rs` small.

use super::*;

fn pretty_len(value: &Value) -> usize {
    serde_json::to_string_pretty(value).unwrap().len()
}

#[test]
fn small_payloads_pass_through_unchanged() {
    let value = serde_json::json!({ "ok": true, "tick": 600 });
    let budget = enforce(value.clone(), false);
    assert!(budget.is_complete());
    assert_eq!(budget.value, value);
    assert_eq!(budget.omitted_bytes, 0);
}

#[test]
fn verbose_never_truncates() {
    let big = serde_json::json!({ "widgets": vec![1; 40_000] });
    let budget = enforce(big, true);
    assert!(budget.is_complete());
}

#[test]
fn oversized_payload_keeps_scalars_and_reports_omitted_bytes() {
    let big = serde_json::json!({
        "ok": true,
        "tick": 600,
        "state_hash": "ed1947465865795a",
        "widgets": (0..2_000).map(|i| serde_json::json!({ "rect": [i, i, i, i] })).collect::<Vec<_>>(),
    });
    let budget = enforce(big, false);
    assert!(budget.truncated);
    assert!(budget.omitted_bytes > 0);
    let value = &budget.value;
    assert_eq!(value["ok"], true);
    assert_eq!(value["state_hash"], "ed1947465865795a");
    assert_eq!(value["payload_truncated"], true);
    assert!(value.get("truncated").is_none(), "no key collision");
    assert!(value.get("widgets").is_none(), "the big array is shed");
    assert!(measure(value) <= STDOUT_JSON_CAP_BYTES);
}

#[test]
fn truncated_payload_stays_under_the_cap() {
    let big = serde_json::json!({
        "ok": true,
        "rows": (0..20_000).map(|i| serde_json::json!({ "id": i })).collect::<Vec<_>>(),
    });
    let budget = enforce(big, false);
    assert!(budget.truncated);
    assert!(measure(&budget.value) <= STDOUT_JSON_CAP_BYTES);
}

#[test]
fn an_oversized_scalar_is_shortened_until_it_fits() {
    let big = serde_json::json!({
        "ok": false,
        "message": "x".repeat(200_000),
        "tick": 7,
    });
    let budget = enforce(big, false);
    assert!(budget.truncated);
    let value = &budget.value;
    assert!(measure(value) <= STDOUT_JSON_CAP_BYTES);
    assert!(
        value["message"].as_str().is_some(),
        "scalar survives shortened"
    );
    assert_eq!(value["tick"], 7);
    assert_eq!(value["payload_truncated"], true);
}

#[test]
fn non_object_payloads_are_left_alone() {
    let budget = enforce(serde_json::json!([1, 2, 3]), false);
    assert!(budget.is_complete());
}

#[test]
fn oversized_array_and_scalar_payloads_respect_cap() {
    let big_array = Value::Array(
        (0..2_000)
            .map(|i| serde_json::json!({ "id": i, "label": "item-payload-value" }))
            .collect(),
    );
    let arr_budget = enforce(big_array, false);
    assert!(arr_budget.truncated);
    assert!(arr_budget.omitted_bytes > 0);
    assert!(measure(&arr_budget.value) <= STDOUT_JSON_CAP_BYTES);
    assert_eq!(arr_budget.value["payload_truncated"], true);

    let big_scalar = Value::String("z".repeat(120_000));
    let scalar_budget = enforce(big_scalar, false);
    assert!(scalar_budget.truncated);
    assert!(scalar_budget.omitted_bytes > 0);
    assert!(measure(&scalar_budget.value) <= STDOUT_JSON_CAP_BYTES);
    assert_eq!(scalar_budget.value["payload_truncated"], true);
}

#[test]
fn a_700_object_array_is_shed_and_the_envelope_fits_the_cap() {
    let items: Vec<Value> = (0..700)
        .map(|i| {
            serde_json::json!({
                "a": i,
                "b": format!("name-{i}-{}", "x".repeat(24)),
                "c": true,
            })
        })
        .collect();
    let full = serde_json::json!({
        "ok": true,
        "tick": 600,
        "state_hash": "ed1947465865795a",
        "items": items,
    });
    assert!(measure(&full) > STDOUT_JSON_CAP_BYTES);
    let budget = enforce(full, false);
    assert!(budget.truncated);
    assert!(budget.omitted_bytes > 0);
    assert_eq!(budget.value["payload_truncated"], true);
    assert_eq!(
        budget.value["payload_truncated"].as_bool(),
        Some(budget.omitted_bytes > 0)
    );
    assert_eq!(budget.value["ok"], true);
    assert_eq!(budget.value["state_hash"], "ed1947465865795a");
    assert!(budget.value.get("items").is_none(), "the array goes whole");
    assert!(measure(&budget.value) <= STDOUT_JSON_CAP_BYTES);
}

#[test]
fn fifty_long_validation_errors_fit_the_cap_and_report_consistently() {
    let errors: Vec<Value> = (0..50)
        .map(|i| {
            serde_json::json!({
                "path": format!("/root_entities/{i}/components/ShapeSdf"),
                "code": "schema",
                "message": "m".repeat(600),
                "hint": "h".repeat(200),
            })
        })
        .collect();
    let full = serde_json::json!({
        "ok": false,
        "file": "main.scene.json",
        "errors": errors,
        "warnings": [],
        "truncated": false,
    });
    assert!(measure(&full) > STDOUT_JSON_CAP_BYTES);
    let budget = enforce(full, false);
    assert!(measure(&budget.value) <= STDOUT_JSON_CAP_BYTES);
    assert_eq!(budget.truncated, budget.omitted_bytes > 0);
    assert_eq!(budget.value["payload_truncated"], true);
    assert!(budget.value["omitted_bytes"].as_u64().unwrap() > 0);
    assert_eq!(budget.value["ok"], false);
    assert_eq!(budget.value["file"], "main.scene.json");
    assert_eq!(budget.value["truncated"], false, "no key collision");
}

#[test]
fn measurement_matches_pretty_printed_length() {
    let value = serde_json::json!({ "a": 1, "b": [1, 2, 3] });
    assert_eq!(measure(&value), pretty_len(&value));
}
