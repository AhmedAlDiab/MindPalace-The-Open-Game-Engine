//! Integration tests for `mp serve` handshake, fixture parity, and dual-server lock isolation.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

static COUNTER: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "mp-serve-test-{tag}-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

#[test]
fn serve_matches_checked_in_transcript_and_rejects_version_mismatch() {
    let fixture_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let transcript = std::fs::read_to_string(fixture_dir.join("serve_transcript.jsonl"))
        .unwrap()
        .replace("\r\n", "\n");

    let mut child = Command::new(mp())
        .args(["serve"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(transcript.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(
        out.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let stdout = String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n");
    let lines: Vec<serde_json::Value> = stdout
        .lines()
        .map(|l| serde_json::from_str(l).expect("valid JSON line"))
        .collect();
    assert_eq!(lines.len(), 4);
    assert_eq!(lines[0]["type"], "hello_ack");
    assert_eq!(lines[0]["protocol_version"], 1);
    assert_eq!(lines[1]["id"], 1);
    assert_eq!(lines[1]["result"]["pong"], true);
    assert_eq!(lines[2]["id"], 2);
    assert_eq!(lines[2]["result"]["component"], "Transform");
    assert_eq!(lines[3]["id"], 3);
    assert_eq!(lines[3]["result"]["status"], "bye");

    // Version mismatch must fail closed naming both versions.
    let mut bad = Command::new(mp())
        .args(["serve"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    bad.stdin
        .as_mut()
        .unwrap()
        .write_all(b"{\"type\":\"hello\",\"protocol_version\":99}\n")
        .unwrap();
    let bad_out = bad.wait_with_output().unwrap();
    assert_eq!(bad_out.status.code(), Some(1));
    let err: serde_json::Value = serde_json::from_slice(&bad_out.stdout).unwrap();
    assert_eq!(err["error_code"], "PROTOCOL_VERSION_MISMATCH");
    assert_eq!(err["client_version"], 99);
    assert_eq!(err["server_version"], 1);
    assert!(err["error"].as_str().unwrap().contains("99"));
}

#[test]
fn dual_serve_instances_isolate_session_locks_and_clean_up() {
    let dir_a = temp_dir("a");
    let dir_b = temp_dir("b");
    let sess_a = dir_a.join("session");
    let sess_b = dir_b.join("session");

    let mut a = Command::new(mp())
        .args([
            "serve",
            dir_a.to_str().unwrap(),
            "--session-dir",
            sess_a.to_str().unwrap(),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut b = Command::new(mp())
        .args([
            "serve",
            dir_b.to_str().unwrap(),
            "--session-dir",
            sess_b.to_str().unwrap(),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();

    let payload = b"{\"type\":\"hello\",\"protocol_version\":1}\n{\"id\":1,\"op\":\"ping\"}\n{\"id\":2,\"op\":\"shutdown\"}\n";
    a.stdin.as_mut().unwrap().write_all(payload).unwrap();
    b.stdin.as_mut().unwrap().write_all(payload).unwrap();
    let out_a = a.wait_with_output().unwrap();
    let out_b = b.wait_with_output().unwrap();
    assert_eq!(out_a.status.code(), Some(0));
    assert_eq!(out_b.status.code(), Some(0));
    assert!(
        !sess_a.join("session.lock").exists(),
        "lock A should be cleaned up"
    );
    assert!(
        !sess_b.join("session.lock").exists(),
        "lock B should be cleaned up"
    );

    let _ = std::fs::remove_dir_all(&dir_a);
    let _ = std::fs::remove_dir_all(&dir_b);
}

#[test]
fn serve_rejects_path_escape_and_forwards_expect_rev() {
    let dir = temp_dir("sec");
    let scene = dir.join("scene.json");
    std::fs::write(
        &scene,
        r#"{"version":1,"name":"s","canvas":{"width":64,"height":64},"root_entities":[]}"#,
    )
    .unwrap();
    let mut child = Command::new(mp())
        .args(["serve", dir.to_str().unwrap()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let abs_escape = format!("{}/../escape.json", dir.to_str().unwrap());
    let reqs = [
        r#"{"type":"hello","protocol_version":1}"#.to_owned(),
        r#"{"id":1,"op":"validate","params":{"path":"../escape.json"}}"#.to_owned(),
        format!(
            r#"{{"id":2,"op":"validate","params":{{"path":{}}}}}"#,
            serde_json::to_string(&abs_escape).unwrap()
        ),
        r#"{"id":3,"op":"scene_patch","params":{"path":"scene.json","patch":[{"op":"replace","path":"/name","value":"x"}],"expect_rev":"deadbeef"}}"#.to_owned(),
        r#"{"id":4,"op":"shutdown"}"#.to_owned(),
    ]
    .join("\n")
        + "\n";
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(reqs.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let text = String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n");
    let lines: Vec<serde_json::Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines[1]["ok"], false);
    assert_eq!(lines[1]["result"]["error_code"], "PATH_ESCAPE");
    assert_eq!(lines[2]["ok"], false);
    assert_eq!(lines[2]["result"]["error_code"], "PATH_ESCAPE");
    assert_eq!(lines[3]["ok"], false);
    assert_eq!(lines[3]["exit_code"], 5);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn serve_recovers_stale_pid_session_lock() {
    let dir = temp_dir("stale");
    let sess = dir.join("session");
    std::fs::create_dir_all(&sess).unwrap();
    let lock_path = sess.join("session.lock");

    // Obtain a guaranteed-dead PID by spawning and waiting on a short-lived process.
    let dead_pid = Command::new(mp())
        .arg("--version")
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let pid = dead_pid.id();
    let _ = dead_pid.wait_with_output().unwrap();

    std::fs::write(&lock_path, format!("pid={pid}\n")).unwrap();
    let mut child = Command::new(mp())
        .args([
            "serve",
            dir.to_str().unwrap(),
            "--session-dir",
            sess.to_str().unwrap(),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(b"{\"type\":\"hello\",\"protocol_version\":1}\n{\"id\":1,\"op\":\"ping\"}\n{\"id\":2,\"op\":\"shutdown\"}\n")
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    assert!(
        !lock_path.exists(),
        "recovered stale session lock should be cleaned up on exit"
    );

    // Live PID lock must still fail closed with exit 5 and remain untouched.
    let live_contents = format!("pid={}\n", std::process::id());
    std::fs::write(&lock_path, &live_contents).unwrap();
    let blocked = Command::new(mp())
        .args([
            "serve",
            dir.to_str().unwrap(),
            "--session-dir",
            sess.to_str().unwrap(),
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    assert_eq!(blocked.status.code(), Some(5));
    assert_eq!(std::fs::read_to_string(&lock_path).unwrap(), live_contents);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn serve_rejects_flag_injection_on_positional_arguments() {
    let dir = temp_dir("flag-inj");
    let canon = dir.canonicalize().unwrap();
    let mut child = Command::new(mp())
        .args(["serve", canon.to_str().unwrap()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let reqs = [
        r#"{"type":"hello","protocol_version":1}"#,
        r#"{"id":1,"op":"validate","params":{"path":"--allow-invalid"}}"#,
        r#"{"id":2,"op":"schema","params":{"component":"--help"}}"#,
        r#"{"id":3,"op":"playtest","params":{"path":".","out":"--help"}}"#,
        r#"{"id":4,"op":"scene_patch","params":{"path":".","patch":[],"expect_rev":"--allow-invalid"}}"#,
        r#"{"id":5,"op":"shutdown"}"#,
    ]
    .join("\n")
        + "\n";
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(reqs.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let text = String::from_utf8(out.stdout).unwrap().replace("\r\n", "\n");
    let lines: Vec<serde_json::Value> = text
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 6);
    for (idx, line) in lines.iter().enumerate().take(5).skip(1) {
        assert_eq!(line["ok"], false, "idx={idx}: {line}");
        assert_eq!(
            line["result"]["error_code"], "FLAG_INJECTION",
            "idx={idx}: {line}"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn serve_dispatches_graph_query_op() {
    let dir = temp_dir("graph-op");
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/graph-project");
    std::fs::create_dir_all(dir.join("scenes")).unwrap();
    std::fs::copy(src.join("mindpalace.toml"), dir.join("mindpalace.toml")).unwrap();
    std::fs::copy(
        src.join("scenes/level2.scene.json"),
        dir.join("scenes/level2.scene.json"),
    )
    .unwrap();
    let build = Command::new(mp())
        .args(["graph", "build", dir.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(build.status.success());
    let sess = dir.join(".mp/serve_sess");
    let mut child = Command::new(mp())
        .args([
            "serve",
            dir.to_str().unwrap(),
            "--session-dir",
            sess.to_str().unwrap(),
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let req = "{\"type\":\"hello\",\"protocol_version\":1}\n{\"id\":1,\"op\":\"graph\",\"params\":{\"op\":\"find\",\"symbol\":\"goal\"}}\n{\"id\":2,\"op\":\"shutdown\"}\n";
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(req.as_bytes())
        .unwrap();
    drop(child.stdin.take());
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let lines: Vec<serde_json::Value> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines[1]["ok"], true);
    assert_eq!(lines[1]["result"]["command"], "graph query");
    let _ = std::fs::remove_dir_all(&dir);
}
