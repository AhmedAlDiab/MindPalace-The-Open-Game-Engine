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
