//! Verifies every embedded Rust scaffold template (`rust`, `luau`, `3d`, `slice`)
//! generates `rustfmt`-clean source files.

use std::path::Path;
use std::process::Command;

fn collect_rs_files(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

#[test]
fn all_scaffold_templates_are_rustfmt_clean() {
    let mp = env!("CARGO_BIN_EXE_mp");
    for template in ["rust", "luau", "3d", "slice"] {
        let root = std::env::temp_dir().join(format!(
            "mp-scaffold-fmt-{}-{}",
            template,
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let status = Command::new(mp)
            .args([
                "new",
                root.to_str().unwrap(),
                "--name",
                "demo",
                "--template",
                template,
            ])
            .status()
            .expect("failed to invoke mp new");
        assert!(status.success(), "mp new --template {template} failed");

        let mut rs_files = Vec::new();
        collect_rs_files(&root, &mut rs_files);
        assert!(
            !rs_files.is_empty(),
            "template {template} produced no .rs files"
        );
        rs_files.sort();
        let output = Command::new("rustfmt")
            .args(["--check", "--edition", "2024"])
            .args(&rs_files)
            .output()
            .expect("failed to run rustfmt");
        let _ = std::fs::remove_dir_all(&root);
        assert!(
            output.status.success(),
            "template `{template}` failed rustfmt --check:\n{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
    }
}

#[test]
fn scaffold_canvas_override_keeps_entities_inside_bounds() {
    let mp = env!("CARGO_BIN_EXE_mp");
    for template in ["rust", "luau", "3d", "slice"] {
        let root = std::env::temp_dir().join(format!(
            "mp-scaffold-canvas-{template}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&root);
        let status = Command::new(mp)
            .args([
                "new",
                root.to_str().unwrap(),
                "--name",
                "demo",
                "--template",
                template,
                "--canvas",
                "960x540",
            ])
            .status()
            .expect("failed to invoke mp new --canvas");
        assert!(
            status.success(),
            "mp new --template {template} --canvas failed"
        );
        let scene_text =
            std::fs::read_to_string(root.join("scenes/main.scene.json")).expect("scene file");
        let scene: serde_json::Value = serde_json::from_str(&scene_text).expect("valid JSON");
        assert_eq!(scene["canvas"]["width"], 960);
        assert_eq!(scene["canvas"]["height"], 540);
        if let Some(entities) = scene["root_entities"].as_array() {
            for ent in entities {
                if let Some(cam) = ent["components"].get("Camera2D") {
                    assert_eq!(cam["x"].as_f64(), Some(480.0), "{template} camera x");
                    assert_eq!(cam["y"].as_f64(), Some(270.0), "{template} camera y");
                }
                if let Some(tr) = ent["components"].get("Transform") {
                    let x = tr["x"].as_f64().unwrap_or(0.0);
                    let y = tr["y"].as_f64().unwrap_or(0.0);
                    assert!(
                        (0.0..=960.0).contains(&x) && (0.0..=540.0).contains(&y),
                        "{template}: entity {:?} transform ({x}, {y}) outside 960x540",
                        ent["name"]
                    );
                }
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
