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
