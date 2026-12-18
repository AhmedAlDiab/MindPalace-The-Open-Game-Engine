mod android_java_harness;

use std::{fs, path::Path};

fn source(relative: &str) -> String {
    fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(relative))
        .unwrap()
        .replace("\r\n", "\n")
}

#[test]
fn policies_reject_before_open_and_preserve_defaults_in_both_adapters() {
    let path = "android/app/src/features/playgames/java/";
    let template = source(&format!("templates/{path}PlayGamesAdapter.java"));
    assert_eq!(
        template.replace("__PACKAGE__", "com.mindpalace.m2"),
        source(&format!(
            "../../examples/m2_arcade/{path}com/mindpalace/m2/PlayGamesAdapter.java"
        ))
    );
    let commit = template.split("void snapshotCommit(").nth(1).unwrap();
    let open = commit.find("snapshot(\"snapshot_commit\"").unwrap();
    for rejection in [
        "manual_conflict_resolution_unsupported",
        "unknown_conflict_policy",
    ] {
        assert!(commit.find(rejection).unwrap() < open);
    }
    assert!(commit[..open].contains("policy != null"));
    assert!(commit[..open].contains("if (rejection != null)"));
    assert!(commit[..open].contains(".put(\"ok\", false).put(\"error\", rejection)"));
    let resolution = template
        .split("private static int resolutionPolicy")
        .nth(1)
        .unwrap();
    assert!(resolution.contains("\"longest_playtime\".equals(policy)"));
    assert!(
        resolution.contains("return SnapshotsClient.RESOLUTION_POLICY_MOST_RECENTLY_MODIFIED;")
    );
    assert!(!template.contains("RESOLUTION_POLICY_MANUAL"));
}

#[test]
fn shim_preserves_null_and_absent_policies_without_changing_empty_strings() {
    for relative in [
        "templates/android/app/src/main/java/EngineShim.java",
        "../../examples/m2_arcade/android/app/src/main/java/com/mindpalace/m2/EngineShim.java",
    ] {
        let shim = source(relative);
        assert!(shim.contains("optionalString(json, \"policy\")"));
        assert!(shim.contains(
            "json == null || !json.has(key) || json.isNull(key) ? null : optString(json, key)"
        ));
        assert!(shim.contains("return json == null ? \"\" : json.optString(key, \"\");"));
    }
}

#[test]
fn execute_java_policy_defaults_and_rejections() {
    android_java_harness::run_scenario("playgames_responses_and_limits");
}
