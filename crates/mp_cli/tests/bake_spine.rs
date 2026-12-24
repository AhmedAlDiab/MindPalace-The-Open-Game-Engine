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
