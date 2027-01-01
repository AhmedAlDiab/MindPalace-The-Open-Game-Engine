//! Process-seam tests: no GPU access, global environment changes, or long sleeps.

use super::*;

static FILE_TESTS: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Only the explicitly selected child test exits early; ordinary runs do nothing.
#[test]
fn controlled_child() {
    let Ok(mode) = std::env::var("MP_TEST_GPU_CHILD") else {
        return;
    };
    match mode.as_str() {
        "block" => std::thread::sleep(Duration::from_secs(2)),
        "nonzero" => std::process::exit(7),
        "oversized" => std::io::stdout()
            .write_all(&vec![b'x'; MAX_OUTPUT as usize + 1])
            .unwrap(),
        "malformed" => print!("not JSON"),
        "harness" => print!("{{\"error\":\"test\"}}"),
        _ => panic!("unexpected child mode"),
    }
    std::io::stdout().flush().unwrap();
    std::process::exit(0);
}

fn child_command(mode: &str) -> Command {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.args([
        "--exact",
        "doctor_gpu::tests::controlled_child",
        "--nocapture",
    ]);
    command
        .env("MP_TEST_GPU_CHILD", mode)
        .env_remove(WORKER_MARKER);
    command
}

fn output_paths() -> std::collections::BTreeSet<PathBuf> {
    let prefix = format!("mp-doctor-gpu-{}-", std::process::id());
    fs::read_dir(std::env::temp_dir())
        .unwrap()
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(&prefix))
        .map(|entry| entry.path())
        .collect()
}

#[test]
fn worker_process_bounds_rejects_bad_output_and_cleans_files() {
    let _guard = FILE_TESTS.lock().unwrap();
    let before = output_paths();
    let start = Instant::now();
    let error = run_worker(child_command("block"), Duration::from_millis(80)).unwrap_err();
    assert!(error.contains("timed out"), "{error}");
    assert!(start.elapsed() < Duration::from_secs(2));
    assert_eq!(output_paths(), before);
    for (mode, expected) in [
        ("malformed", "invalid GPU worker JSON"),
        ("harness", "invalid GPU worker JSON"),
        ("nonzero", "GPU worker failed"),
        ("oversized", "bounded regular file"),
    ] {
        let error = run_worker(child_command(mode), Duration::from_secs(2)).unwrap_err();
        assert!(error.contains(expected), "{mode}: {error}");
        assert_eq!(output_paths(), before, "{mode}");
    }
    assert!(
        run_worker(
            Command::new("mp-nonexistent-gpu-worker"),
            Duration::from_millis(80)
        )
        .is_err()
    );
    assert_eq!(output_paths(), before);
}

#[test]
fn worker_json_requires_exact_adapter_or_error_object() {
    let value = json!({ "name": "fake", "backend": "Vulkan", "device_type": "Cpu",
        "driver": "test", "driver_info": "test", "vendor": 0, "device": 1 });
    assert_eq!(
        parse_output(&serde_json::to_vec(&value).unwrap()).unwrap(),
        value
    );
    assert_eq!(
        parse_output(br#"{"error":"unavailable"}"#).unwrap()["error"],
        "unavailable"
    );
    for bytes in [
        b"{}".as_slice(),
        b"null",
        b"[]",
        b"{\"error\":1}",
        b"{\"error\":\"x\"} trailing",
    ] {
        assert!(parse_output(bytes).is_err());
    }
}

#[cfg(unix)]
#[test]
fn output_file_is_private_and_removed_after_close() {
    use std::os::unix::fs::PermissionsExt;
    let _guard = FILE_TESTS.lock().unwrap();
    let output = OutputFile::create().unwrap();
    let path = output.path.clone();
    assert_eq!(
        output
            .file
            .as_ref()
            .unwrap()
            .metadata()
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o600
    );
    drop(output);
    assert!(!path.exists());
}
