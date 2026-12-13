//! Refresh engine-owned shell files while keeping project signing and icons.
use std::path::Path;

use crate::{CliError, manifest::Manifest};

pub fn repair_android_shell(
    path: &Path,
    json: bool,
    verbose: bool,
    dry_run: bool,
    force: bool,
) -> Result<u8, CliError> {
    let root = mp_platform::assets::find_project_root(path)
        .ok_or_else(|| CliError::asset("no project root found for --repair-shell"))?;
    let manifest = Manifest::load(&root)?;
    let name = manifest
        .game
        .name
        .as_deref()
        .or(manifest.project.name.as_deref())
        .unwrap_or("MindPalace Game");
    let app_id = manifest
        .game
        .id
        .clone()
        .unwrap_or_else(|| crate::scaffold::app_id(name));
    let label = manifest.android.app_name.as_deref().unwrap_or(name);
    let gradle_namespace = std::fs::read_to_string(root.join("android/app/build.gradle.kts"))
        .ok()
        .and_then(|text| {
            text.lines()
                .find_map(|line| {
                    line.trim()
                        .strip_prefix("namespace = \"")?
                        .strip_suffix('"')
                })
                .map(str::to_owned)
        })
        .unwrap_or_else(|| crate::scaffold::namespace(name));
    // Java source packages and directories remain at the scaffold's stable
    // default; only Gradle's Android namespace is user-preserved metadata.
    let package = crate::scaffold::namespace(name);
    let project = crate::scaffold::package_name(name);
    let report = super::write_shell(
        &root,
        super::ShellOptions {
            package: &package,
            app_id: &app_id,
            label,
            project: &project,
            preserve_icons: true,
            dry_run,
            force,
            namespace: Some(&gradle_namespace),
        },
    )?;
    if json {
        let mut value = serde_json::json!({
            "ok": !report.blocked,
            "repaired": "android",
            "project": root.display().to_string(),
            "dry_run": dry_run,
            "changed_files": report.changed_files,
            "upgraded": report.upgraded,
            "user_modified": report.user_modified,
        });
        if report.blocked {
            crate::failure_fields(&mut value, crate::EXIT_VALIDATION, "shell repair blocked");
        }
        crate::print_json_with(&value, verbose);
    } else {
        println!(
            "{} {}/android ({} files)",
            if dry_run { "would repair" } else { "repaired" },
            root.display(),
            report.changed_files.len()
        );
        for (label, files) in [
            ("upgraded", &report.upgraded),
            ("user_modified", &report.user_modified),
        ] {
            if !files.is_empty() {
                println!("{label}: {}", files.join(", "));
            }
        }
    }
    if report.blocked {
        eprintln!("shell repair refused user-modified files; use --force to replace them");
        return Ok(crate::EXIT_VALIDATION);
    }
    Ok(0)
}

#[cfg(test)]
mod tests {
    #[test]
    fn repair_preserves_signing_and_custom_icons() {
        let root = std::env::temp_dir().join(format!("mp-repair-shell-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("mindpalace.toml"),
            "[project]\nname='custom'\n[game]\nid='org.example.custom'\n",
        )
        .unwrap();
        let android = root.join("android");
        let icon = android.join("app/src/main/res/mipmap-xxhdpi/ic_launcher.png");
        std::fs::create_dir_all(icon.parent().unwrap()).unwrap();
        std::fs::write(&icon, b"custom icon").unwrap();
        std::fs::write(android.join("keystore.properties"), b"private signing").unwrap();
        super::repair_android_shell(&root, false, false, false, false).unwrap();
        assert_eq!(std::fs::read(&icon).unwrap(), b"custom icon");
        assert_eq!(
            std::fs::read(android.join("keystore.properties")).unwrap(),
            b"private signing"
        );
        let gradle = android.join("app/build.gradle.kts");
        let gradle_text = std::fs::read_to_string(&gradle).unwrap();
        assert!(gradle_text.contains("generated/mpJniLibs"));
        let preserved_namespace = gradle_text.replace(
            "namespace = \"com.mindpalace.custom\"",
            "namespace = \"org.custom.preserved\"",
        );
        std::fs::write(&gradle, preserved_namespace).unwrap();

        let managed = android.join("app/proguard-rules.pro");
        std::fs::remove_file(&managed).unwrap();
        super::repair_android_shell(&root, false, false, true, false).unwrap();
        assert!(!managed.exists(), "dry-run must not create missing files");
        assert!(
            std::fs::read_to_string(&gradle)
                .unwrap()
                .contains("namespace = \"org.custom.preserved\"")
        );

        std::fs::write(&managed, "user modification\n").unwrap();
        assert_eq!(
            super::repair_android_shell(&root, false, false, false, false).unwrap(),
            1
        );
        assert_eq!(
            std::fs::read_to_string(&managed).unwrap(),
            "user modification\n"
        );
        super::repair_android_shell(&root, false, false, false, true).unwrap();
        assert_ne!(
            std::fs::read_to_string(&managed).unwrap(),
            "user modification\n"
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
