use std::{fs, path::Path};

#[test]
fn storage_reads_preflight_before_hex_with_exact_java_boundaries() {
    let mut methods = Vec::new();
    for path in [
        "templates/android/app/src/main/java/EngineShim.java",
        "../../examples/m2_arcade/android/app/src/main/java/com/mindpalace/m2/EngineShim.java",
        "../../examples/m4_hybrid_3d/android/app/src/main/java/com/mindpalace/m4/EngineShim.java",
    ] {
        let shim = source(path);
        let read = shim
            .split("private void storageRead(")
            .nth(1)
            .unwrap()
            .split("private static boolean storageValueFits(")
            .next()
            .unwrap();
        assert!(
            read.find("!storageValueFits(key, value.length)").unwrap()
                < read.find("toHex(value)").unwrap()
        );
        assert!(read.contains("result.put(\"key\", key)"));
        assert!(
            read.contains("result.put(\"error\", \"io\").put(\"detail\", \"payload_too_large\")")
        );
        let method = shim
            .split("private static boolean storageValueFits(")
            .nth(1)
            .unwrap()
            .split("private void storageWrite(")
            .next()
            .unwrap();
        methods.push(format!("private static boolean storageValueFits({method}"));
    }
    assert_eq!(methods[0], methods[1]);
    assert_eq!(methods[0], methods[2]);
    let harness = r#"
import java.nio.charset.StandardCharsets;
class StorageLimitContract {
    static final int MAX_JNI_PAYLOAD = 16 * 1024 * 1024;
    static class JSONObject {
        static String quote(String key) { return "\"" + key + "\""; }
    }
    METHOD
    static void check(boolean condition) { if (!condition) throw new AssertionError(); }
    public static void main(String[] args) {
        int exact = (MAX_JNI_PAYLOAD - 20) / 2;
        check(storageValueFits("a", exact));
        check(!storageValueFits("a", exact + 1));
        check(!storageValueFits("a", Integer.MAX_VALUE));
        check(storageValueFits("ab", exact - 1));
        check(!storageValueFits("ab", exact));
    }
}
"#
    .replace("METHOD", &methods[0]);
    let dir = std::env::temp_dir().join(format!("mp-storage-limit-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("StorageLimitContract.java");
    fs::write(&path, harness).unwrap();
    let output = std::process::Command::new("java")
        .arg(&path)
        .output()
        .unwrap();
    fs::remove_dir_all(dir).unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn source(relative: &str) -> String {
    fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join(relative))
        .unwrap()
        .replace("\r\n", "\n")
}

#[test]
fn oversized_storage_reply_is_keyed_io_failure_in_all_shims() {
    let paths = [
        "templates/android/app/src/main/java/EngineShim.java",
        "../../examples/m2_arcade/android/app/src/main/java/com/mindpalace/m2/EngineShim.java",
        "../../examples/m4_hybrid_3d/android/app/src/main/java/com/mindpalace/m4/EngineShim.java",
    ];
    let mut bodies = Vec::new();
    for path in paths {
        let shim = source(path);
        let body = shim
            .split("private void emitStorage(")
            .nth(1)
            .unwrap()
            .split("private void ")
            .next()
            .unwrap()
            .to_owned();
        assert!(body.contains("bytes.length > MAX_JNI_PAYLOAD"));
        assert!(body.contains(
            "new JSONObject().put(\"error\", \"io\").put(\"detail\", \"payload_too_large\")"
        ));
        assert!(body.contains("if (!original.isNull(\"key\")) failure.put(\"key\", original.optString(\"key\", null));"));
        bodies.push(body);
    }
    assert_eq!(bodies[0], bodies[1]);
    assert_eq!(bodies[0], bodies[2]);
    assert_eq!(
        mp_platform::decode_reply(br#"{"error":"io","detail":"payload_too_large","key":"slot"}"#),
        mp_platform::StorageReply::Failed {
            key: Some("slot".into()),
            reason: "io: payload_too_large".into()
        }
    );
    assert_eq!(
        mp_platform::decode_reply(br#"{"error":"io","detail":"payload_too_large"}"#),
        mp_platform::StorageReply::Failed {
            key: None,
            reason: "io: payload_too_large".into()
        }
    );
}

#[test]
fn url_and_storage_logs_expose_only_operations_and_results() {
    let template = source("templates/android/app/src/main/java/EngineShim.java");
    let m2 = source(
        "../../examples/m2_arcade/android/app/src/main/java/com/mindpalace/m2/EngineShim.java",
    );
    let m4 = source(
        "../../examples/m4_hybrid_3d/android/app/src/main/java/com/mindpalace/m4/EngineShim.java",
    );
    assert_eq!(template.replace("__PACKAGE__", "com.mindpalace.m2"), m2);
    // M4 omits optional service bridges but shares the URL and storage methods.
    fn shared(shim: &str) -> &str {
        let start = shim.find("private void openUrl(").unwrap();
        let end = shim.find("private static String toHex(").unwrap();
        &shim[start..end]
    }
    assert_eq!(shared(&template), shared(&m4));
    let logs: Vec<_> = shared(&template)
        .lines()
        .map(str::trim)
        .filter(|line| line.contains("Log."))
        .collect();
    assert_eq!(
        logs,
        [
            r#"android.util.Log.w("MindPalace", "openUrl failed");"#,
            r#"android.util.Log.w("MindPalace", "toast failed");"#,
            r#"android.util.Log.i("MindPalace", "storage read missing");"#,
            r#"android.util.Log.i("MindPalace", "storage read ok");"#,
            r#"android.util.Log.e("MindPalace", "storage read failed");"#,
            r#"android.util.Log.i("MindPalace", "storage write ok");"#,
            r#"android.util.Log.e("MindPalace", "storage write failed");"#,
            r#"android.util.Log.i("MindPalace", "storage delete ok");"#,
            r#"android.util.Log.e("MindPalace", "storage delete failed");"#,
            r#"android.util.Log.e("MindPalace", "storage " + operation + ": bad payload");"#,
            r#"android.util.Log.i("MindPalace", "storage list ok");"#,
            r#"android.util.Log.e("MindPalace", "storage list failed");"#,
        ]
    );
}

#[test]
fn ad_exception_fallback_quotes_placement_in_template_and_m2_only() {
    let template = source("templates/android/app/src/main/java/EngineShim.java");
    let body = template
        .split("private void postAd(")
        .nth(1)
        .unwrap()
        .split("private void ")
        .next()
        .unwrap();
    assert!(body.contains("String kind, String placement, boolean loading"));
    assert!(body.contains("JSONObject.quote(placement)"));
    assert!(body.contains(r#"\"placement\":"#));
    for call in template.lines().filter(|line| line.contains("-> postAd(")) {
        assert!(call.contains("placement(payloadObject(payload))"));
    }
    let m4 = source(
        "../../examples/m4_hybrid_3d/android/app/src/main/java/com/mindpalace/m4/EngineShim.java",
    );
    assert_eq!(
        m4,
        template.replace("package __PACKAGE__;", "package com.mindpalace.m4;"),
        "m4 EngineShim must match unified template"
    );
}

#[test]
fn save_rejects_before_clearing_state_or_building_hex_payload() {
    let android = source("../mp_android/src/android.rs");
    let save = android
        .split("fn save(&self, key: &str, value: &[u8])")
        .nth(1)
        .unwrap()
        .split("fn delete(")
        .next()
        .unwrap()
        .split_whitespace()
        .collect::<String>();
    let bad_key = save
        .find(r#"ifvalidate_key(key).is_err(){self.reject_storage_key("save",key,"bad_payload");return;}"#)
        .unwrap();
    let too_large = save
        .find(r#"if!services::storage_value_fits(key,value.len()){self.reject_storage_key("save",key,"value_too_large");return;}"#)
        .unwrap();
    assert!(bad_key < too_large);
    assert!(too_large < save.find("self.storage_state().clear(key)").unwrap());
    assert!(
        too_large
            < save
                .find("services::storage_value_payload(key,value)")
                .unwrap()
    );
    let rejection = android
        .split("fn reject_storage_key(")
        .nth(1)
        .unwrap()
        .split("fn dispatch_wire(")
        .next()
        .unwrap()
        .split_whitespace()
        .collect::<String>();
    assert!(
        rejection.contains(r#"letreply=serde_json::json!({"key":key,"error":code}).to_string();"#)
    );
    assert!(
        rejection
            .contains("crate::jni::push_event(PlatformEvent::StorageEvent(reply.into_bytes()))")
    );
}
