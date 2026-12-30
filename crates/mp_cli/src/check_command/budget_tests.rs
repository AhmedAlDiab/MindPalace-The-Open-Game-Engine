use super::*;

#[test]
fn budget_gate_passes_within_ceiling_and_fails_when_exceeded() {
    let measured = MeasuredBudget {
        draw_calls: Some(12),
        batch_count: Some(4),
        allocations: Some(0),
        p50_ms: 0.4,
        p95_ms: 1.2,
        p99_ms: 1.8,
    };
    let ok_ceiling = SceneBudgetCeiling {
        draw_calls: Some(16),
        batch_count: Some(8),
        allocations: Some(0),
        p95_ms: None,
    };
    assert!(evaluate_budget(&measured, Some(&ok_ceiling)).is_empty());

    let tight = SceneBudgetCeiling {
        draw_calls: Some(4),
        batch_count: Some(2),
        allocations: None,
        p95_ms: Some(0.5),
    };
    let v = evaluate_budget(&measured, Some(&tight));
    assert_eq!(v.len(), 3);
    let stage = budget_stage_json(&measured, &v, true);
    assert_eq!(stage["ok"], false);
    assert_eq!(stage["error_code"], "BUDGET_EXCEEDED");
    assert!(
        stage["error"]
            .as_str()
            .unwrap()
            .contains("over budget: draw_calls measured 12 > ceiling 4")
    );
}

#[test]
fn unmeasured_metrics_fail_closed_when_ceiling_is_declared() {
    let measured = MeasuredBudget {
        draw_calls: None,
        batch_count: None,
        allocations: None,
        p50_ms: 0.1,
        p95_ms: 0.2,
        p99_ms: 0.3,
    };
    let ceiling = SceneBudgetCeiling {
        draw_calls: Some(10),
        batch_count: None,
        allocations: None,
        p95_ms: None,
    };
    let v = evaluate_budget(&measured, Some(&ceiling));
    assert_eq!(v.len(), 1);
    let stage = budget_stage_json(&measured, &v, false);
    assert_eq!(stage["ok"], false);
    assert!(stage["draw_calls"].is_null());
    assert!(
        stage["error"]
            .as_str()
            .unwrap()
            .contains("draw_calls ceiling declared in budgets.json")
    );

    assert!(evaluate_budget(&measured, Some(&SceneBudgetCeiling::default())).is_empty());
}

#[test]
fn malformed_and_unknown_key_budgets_json_fail_closed() {
    let dir = std::env::temp_dir().join(format!("mp-budgets-bad-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();

    std::fs::write(dir.join("budgets.json"), "{not json").unwrap();
    let err = load_scene_ceiling(&dir, "scenes/main.scene.json").expect_err("must fail closed");
    assert_eq!(err.code, crate::EXIT_VALIDATION);
    assert!(err.message.contains("invalid"));

    std::fs::write(
        dir.join("budgets.json"),
        r#"{ "scenes": { "scenes/main.scene.json": { "drawcalls": 5 } } }"#,
    )
    .unwrap();
    let err = load_scene_ceiling(&dir, "scenes/main.scene.json").expect_err("must reject typo");
    assert_eq!(err.code, crate::EXIT_VALIDATION);
    assert!(err.message.contains("unknown field"));

    std::fs::write(dir.join("budgets.json"), r#"{ "scene": {} }"#).unwrap();
    let err = load_scene_ceiling(&dir, "scenes/main.scene.json").expect_err("must reject typo");
    assert_eq!(err.code, crate::EXIT_VALIDATION);
    assert!(err.message.contains("unknown field"));

    let _ = std::fs::remove_dir_all(&dir);
}
