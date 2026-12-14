use std::{fs, path::Path, process::Command};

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

fn method(source: &str, signature: &str) -> String {
    let start = source.find(signature).unwrap();
    let open = start + source[start..].find('{').unwrap();
    let mut depth = 0;
    for (offset, byte) in source.as_bytes()[open..].iter().enumerate() {
        match byte {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return source[start..=open + offset].to_owned();
                }
            }
            _ => {}
        }
    }
    panic!("unterminated method");
}

#[test]
fn execute_java_policy_defaults_and_rejections() {
    let adapter = source("templates/android/app/src/features/playgames/java/PlayGamesAdapter.java");
    let shim = source("templates/android/app/src/main/java/EngineShim.java");
    let methods = [
        method(&adapter, "public void snapshotCommit("),
        method(&adapter, "private static int resolutionPolicy("),
        method(&shim, "private static String optionalString("),
        method(&shim, "private static String optString("),
    ]
    .join("\n");
    let harness = r#"
import java.util.*;
class PolicyContract {
    static class JSONException extends Exception {}
    static class JSONObject {
        final Map<String,Object> fields = new HashMap<>();
        JSONObject put(String key, Object value) throws JSONException { fields.put(key, value); return this; }
        boolean has(String key) { return fields.containsKey(key); }
        boolean isNull(String key) { return fields.get(key) == null; }
        String optString(String key, String fallback) {
            Object value = fields.get(key); return value == null ? fallback : value.toString();
        }
    }
    static class SnapshotsClient {
        static final int RESOLUTION_POLICY_LONGEST_PLAYTIME = 1;
        static final int RESOLUTION_POLICY_MOST_RECENTLY_MODIFIED = 2;
    }
    int opens;
    int resolution;
    JSONObject reply;
    void emitSnapshot(JSONObject value) { reply = value; }
    void snapshot(String op, String name, boolean create, byte[] value, String policy) {
        opens++; resolution = resolutionPolicy(policy);
    }
    METHODS
    static void check(boolean condition) { if (!condition) throw new AssertionError(); }
    public static void main(String[] args) throws Exception {
        PolicyContract test = new PolicyContract();
        for (JSONObject input : new JSONObject[] {null, new JSONObject(), new JSONObject().put("policy", null)}) {
            String policy = optionalString(input, "policy");
            check(policy == null);
            test.snapshotCommit("slot", new byte[0], policy);
            check(test.resolution == SnapshotsClient.RESOLUTION_POLICY_MOST_RECENTLY_MODIFIED);
        }
        check(test.opens == 3 && test.reply == null);
        check(resolutionPolicy(null) == SnapshotsClient.RESOLUTION_POLICY_MOST_RECENTLY_MODIFIED);
        for (String policy : new String[] {"", "unknown", "manual"}) {
            check(optionalString(new JSONObject().put("policy", policy), "policy").equals(policy));
            test.snapshotCommit("slot", new byte[0], policy);
            check(test.opens == 3);
            check(Boolean.FALSE.equals(test.reply.fields.get("ok")));
            check(test.reply.fields.get("error").equals(policy.equals("manual")
                ? "manual_conflict_resolution_unsupported" : "unknown_conflict_policy"));
        }
        for (String policy : new String[] {"most_recently_modified", "longest_playtime"}) {
            test.snapshotCommit("slot", new byte[0], policy);
            check(test.resolution == (policy.equals("longest_playtime") ? 1 : 2));
        }
        check(test.opens == 5);
    }
}
"#.replace("METHODS", &methods);
    let dir = std::env::temp_dir().join(format!("mp-snapshot-policy-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("PolicyContract.java");
    fs::write(&path, harness).unwrap();
    let output = Command::new("java")
        .arg(&path)
        .output()
        .expect("Java source launcher");
    fs::remove_dir_all(dir).unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
