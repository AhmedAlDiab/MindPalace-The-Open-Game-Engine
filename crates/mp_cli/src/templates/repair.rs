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
    let package = existing_java_package(&root)?.unwrap_or_else(|| crate::scaffold::namespace(name));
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
        .unwrap_or_else(|| package.clone());
    let package_path = package.replace('.', "/");
    for (_, destination) in super::FEATURE_FILES {
        let target = destination.replace("__PACKAGE_PATH__", &package_path);
        mp_platform::assets::resolve_within(&root, &root, &format!("android/{target}"))
            .map_err(|err| CliError::validation(format!("invalid feature path: {err}")))?;
    }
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

fn existing_java_package(root: &Path) -> Result<Option<String>, CliError> {
    let relative = mp_platform::assets::resolve_within(root, root, "android/app/src/main/java")
        .map_err(|err| CliError::validation(format!("invalid Java source root: {err}")))?;
    let java_root = root.join(relative);
    if !java_root.try_exists().map_err(crate::scaffold::io_error)? {
        return Ok(None);
    }
    let mut found = None;
    let mut pending = vec![java_root.clone()];
    while let Some(dir) = pending.pop() {
        for entry in std::fs::read_dir(&dir).map_err(crate::scaffold::io_error)? {
            let entry = entry.map_err(crate::scaffold::io_error)?;
            let kind = entry.file_type().map_err(crate::scaffold::io_error)?;
            if kind.is_symlink() {
                return Err(CliError::validation("symlink in Java source tree"));
            }
            if kind.is_dir() {
                pending.push(entry.path());
            } else if kind.is_file() && entry.file_name() == "MainActivity.java" {
                if found.is_some() {
                    return Err(CliError::validation("multiple MainActivity.java packages"));
                }
                let relative = dir
                    .strip_prefix(&java_root)
                    .map_err(|_| CliError::validation("Java package outside source root"))?;
                let package = relative
                    .iter()
                    .map(|part| part.to_str().unwrap_or_default())
                    .collect::<Vec<_>>()
                    .join(".");
                crate::manifest::validate_game_id(&package)?;
                if Path::new(&package.replace('.', "/")) != relative {
                    return Err(CliError::validation("invalid Java package directory"));
                }
                found = Some(package);
            }
        }
    }
    Ok(found)
}

#[cfg(test)]
mod tests {
    #[test]
    fn renamed_shell_reuses_original_activity_directory() {
        let root = std::env::temp_dir().join(format!("mp-renamed-shell-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let manifest = root.join("mindpalace.toml");
        std::fs::write(&manifest, "[project]\nname='original'\n").unwrap();
        assert_eq!(
            super::repair_android_shell(&root, false, false, false, false).unwrap(),
            0
        );
        let java = root.join("android/app/src/main/java/com/mindpalace");
        let shim = java.join("original/EngineShim.java");
        std::fs::remove_file(&shim).unwrap();
        std::fs::write(&manifest, "[project]\nname='renamed'\n").unwrap();
        assert_eq!(
            super::repair_android_shell(&root, false, false, false, true).unwrap(),
            0
        );
        assert!(
            std::fs::read_to_string(shim)
                .unwrap()
                .contains("package com.mindpalace.original;")
        );
        assert!(!java.join("renamed").exists());
        std::fs::create_dir_all(java.join("other")).unwrap();
        std::fs::write(java.join("other/MainActivity.java"), "").unwrap();
        assert!(super::repair_android_shell(&root, false, false, false, true).is_err());
        std::fs::remove_dir_all(root).unwrap();
    }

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
