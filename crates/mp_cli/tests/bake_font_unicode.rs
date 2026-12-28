//! CLI tests for `mp bake font --preset` and `--chars-file` containment.

use std::path::PathBuf;
use std::process::Command;

use serde_json::Value;

fn mp_bin() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mp-font-unicode-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn bake_font_rejects_escaping_chars_file_and_unknown_preset() {
    let dir = temp_dir("reject");
    let proj = dir.join("proj");
    std::fs::create_dir_all(&proj).unwrap();
    // Create the escaping target on disk so containment causes rejection, not missing file.
    std::fs::write(dir.join("secret.txt"), "leaked-charset\n").unwrap();
    let dummy_ttf = proj.join("dummy.ttf");
    std::fs::write(&dummy_ttf, b"not-a-font").unwrap();

    for bad_file in [
        "../secret.txt",
        "..\\secret.txt",
        "/etc/passwd",
        "C:\\evil.txt",
        "C:evil.txt",
        "\\\\server\\share\\evil.txt",
    ] {
        let out = Command::new(mp_bin())
            .current_dir(&proj)
            .args([
                "bake",
                "font",
                dummy_ttf.to_str().unwrap(),
                "--out",
                "assets/f",
                "--chars-file",
                bad_file,
                "--json",
            ])
            .output()
            .expect("run mp bake font");
        assert_eq!(out.status.code(), Some(1), "expected exit 1 for {bad_file}");
        let j: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(j["ok"], false);
        let err = j["error"].as_str().unwrap_or("");
        assert!(
            !err.contains("No such file") && !err.contains("not found"),
            "bad_file={bad_file} should fail on containment, got: {j}"
        );
    }

    let bad_preset = Command::new(mp_bin())
        .current_dir(&proj)
        .args([
            "bake",
            "font",
            dummy_ttf.to_str().unwrap(),
            "--out",
            "assets/f",
            "--preset",
            "klingon",
            "--json",
        ])
        .output()
        .expect("run mp bake font");
    assert_eq!(bad_preset.status.code(), Some(1));
    let j: Value = serde_json::from_slice(&bad_preset.stdout).unwrap();
    assert_eq!(j["ok"], false);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bake_font_chars_file_reads_valid_utf8_before_font_parse() {
    let dir = temp_dir("utf8");
    let dummy_ttf = dir.join("dummy.ttf");
    std::fs::write(&dummy_ttf, b"not-a-font").unwrap();
    std::fs::write(dir.join("strings.txt"), "Hello Café Привет مرحبا\n").unwrap();

    let out = Command::new(mp_bin())
        .current_dir(&dir)
        .args([
            "bake",
            "font",
            dummy_ttf.to_str().unwrap(),
            "--out",
            "assets/f",
            "--preset",
            "latin1",
            "--chars-file",
            "strings.txt",
            "--json",
        ])
        .output()
        .expect("run mp bake font");
    // Fails only at font parsing (exit 2), proving preset + chars-file succeeded.
    assert_eq!(out.status.code(), Some(2));
    let j: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(
        j["error"]
            .as_str()
            .unwrap_or("")
            .contains("could not parse")
    );

    std::fs::create_dir_all(dir.join("nested")).unwrap();
    std::fs::write(dir.join("nested/strings.txt"), "Aé\n").unwrap();
    let file_only = Command::new(mp_bin())
        .current_dir(&dir)
        .args([
            "bake",
            "font",
            dummy_ttf.to_str().unwrap(),
            "--out",
            "assets/f",
            "--chars-file",
            "nested/strings.txt",
            "--json",
        ])
        .output()
        .expect("run mp bake font");
    assert_eq!(file_only.status.code(), Some(2));
    let j: Value = serde_json::from_slice(&file_only.stdout).unwrap();
    assert!(
        j["error"]
            .as_str()
            .unwrap_or("")
            .contains("could not parse")
    );

    let _ = std::fs::remove_dir_all(&dir);
}
