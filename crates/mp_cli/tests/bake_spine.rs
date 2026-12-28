//! CLI integration tests for `mp bake spine`.

use std::path::PathBuf;
use std::process::Command;

use serde_json::Value;

fn mp_bin() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mp-cli-spine-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn bake_spine_is_deterministic_and_rejects_escaping_out() {
    let dir = temp_dir("det");
    let fixture = r#"{
        "skeleton": { "spine": "3.8.99" },
        "bones": [{ "name": "root" }, { "name": "head", "parent": "root", "y": 40 }],
        "slots": [{ "name": "head_slot", "bone": "head", "attachment": "face" }],
        "animations": {
            "idle": {
                "bones": {
                    "root": {
                        "rotate": [
                            { "time": 0, "angle": 0, "curve": 0.25, "c2": 0, "c3": 0.75, "c4": 1 },
                            { "time": 0.2, "angle": 30 }
                        ]
                    }
                }
            }
        }
    }"#;
    let src = dir.join("hero.json");
    std::fs::write(&src, fixture).unwrap();

    let run = |out_arg: &str| {
        Command::new(mp_bin())
            .current_dir(&dir)
            .args([
                "bake",
                "spine",
                src.to_str().unwrap(),
                "--out",
                out_arg,
                "--fps",
                "30",
                "--json",
            ])
            .output()
            .expect("run mp bake spine")
    };

    let a = run("assets/hero_a.spine.baked.json");
    let b = run("assets/hero_b.spine.baked.json");
    assert_eq!(
        a.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&a.stderr)
    );
    assert_eq!(b.status.code(), Some(0));
    let ja: Value = serde_json::from_slice(&a.stdout).unwrap();
    let jb: Value = serde_json::from_slice(&b.stdout).unwrap();
    assert_eq!(ja["ok"], true);
    assert_eq!(ja["digest"], jb["digest"]);
    assert_eq!(ja["bone_count"], 2);
    assert_eq!(ja["slot_count"], 1);
    std::fs::write(dir.join("mindpalace.toml"), "[project]\nname='demo'\n").unwrap();
    let nested = dir.join("models");
    std::fs::create_dir(&nested).unwrap();
    std::fs::copy(&src, nested.join("hero.json")).unwrap();
    let output = Command::new(mp_bin())
        .current_dir(&nested)
        .args([
            "bake",
            "spine",
            "hero.json",
            "--out",
            "out/hero.spine.baked.json",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(output.status.success());
    let result: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(result["out"], "out/hero.spine.baked.json");
    assert!(dir.join("out/hero.spine.baked.json").is_file());
    assert!(!nested.join("out").exists());
    assert_eq!(
        std::fs::read(dir.join("assets/hero_a.spine.baked.json")).unwrap(),
        std::fs::read(dir.join("assets/hero_b.spine.baked.json")).unwrap()
    );

    for bad in ["../escape.json", "/etc/evil.json", "C:\\evil.json"] {
        let res = run(bad);
        assert_eq!(res.status.code(), Some(1), "expected exit 1 for {bad}");
        let j: Value = serde_json::from_slice(&res.stdout).unwrap();
        assert_eq!(j["ok"], false);
    }

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bake_spine_inspect_is_deterministic_enforces_budgets_and_rejects_corrupt() {
    let dir = temp_dir("inspect");
    let fixture = r#"{
        "skeleton": { "spine": "3.8.99" },
        "bones": [{ "name": "root" }, { "name": "head", "parent": "root", "y": 40 }],
        "slots": [
            { "name": "body_slot", "bone": "root", "attachment": "body" },
            { "name": "head_slot", "bone": "head", "attachment": "face" }
        ],
        "animations": {
            "idle": {
                "bones": {
                    "root": { "rotate": [{ "time": 0, "angle": 0 }, { "time": 0.1, "angle": 15 }] }
                }
            }
        }
    }"#;
    let src = dir.join("hero.json");
    std::fs::write(&src, fixture).unwrap();
    let baked = Command::new(mp_bin())
        .current_dir(&dir)
        .args([
            "bake",
            "spine",
            src.to_str().unwrap(),
            "--out",
            "hero.spine.baked.json",
            "--fps",
            "30",
            "--json",
        ])
        .output()
        .expect("bake spine");
    assert_eq!(baked.status.code(), Some(0));
    let baked_path = dir.join("hero.spine.baked.json");

    let run1 = Command::new(mp_bin())
        .args(["bake", "spine"])
        .arg(&baked_path)
        .args(["--inspect", "--json"])
        .output()
        .expect("inspect 1");
    let run2 = Command::new(mp_bin())
        .args(["bake", "spine"])
        .arg(&baked_path)
        .args(["--inspect", "--json"])
        .output()
        .expect("inspect 2");
    assert_eq!(run1.status.code(), Some(0));
    assert_eq!(run1.stdout, run2.stdout);
    assert!(run1.stdout.len() <= 8_192);
    let parsed: Value = serde_json::from_slice(&run1.stdout).unwrap();
    assert_eq!(parsed["ok"], true);
    assert_eq!(parsed["bone_count"], 2);
    assert_eq!(parsed["slot_count"], 2);
    assert_eq!(parsed["animation_count"], 1);
    assert_eq!(parsed["finite_transforms"], true);
    assert_eq!(parsed["sha256"].as_str().map(str::len), Some(64));

    for flag in [
        vec!["--max-bones", "1"],
        vec!["--max-slots", "1"],
        vec!["--max-bytes", "8"],
    ] {
        let over = Command::new(mp_bin())
            .args(["bake", "spine"])
            .arg(&baked_path)
            .arg("--inspect")
            .args(&flag)
            .arg("--json")
            .output()
            .expect("over budget");
        assert_eq!(over.status.code(), Some(3), "expected exit 3 for {flag:?}");
    }

    let corrupt = dir.join("corrupt.spine.baked.json");
    std::fs::write(&corrupt, b"{bad").unwrap();
    let bad = Command::new(mp_bin())
        .args(["bake", "spine"])
        .arg(&corrupt)
        .args(["--inspect", "--json"])
        .output()
        .expect("bad spine");
    assert_eq!(bad.status.code(), Some(2));

    let _ = std::fs::remove_dir_all(&dir);
}
