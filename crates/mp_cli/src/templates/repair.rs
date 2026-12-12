//! Refresh engine-owned shell files while keeping project signing and icons.
use std::path::Path;

use crate::{CliError, manifest::Manifest};

pub fn repair_android_shell(path: &Path, json: bool, verbose: bool) -> Result<u8, CliError> {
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
    super::write_shell(
        &root,
        &app_id,
        &app_id,
        label,
        &crate::scaffold::package_name(name),
        true,
    )?;
    if json {
        crate::print_json_with(
            &serde_json::json!({
                "ok": true, "repaired": "android", "project": root.display().to_string()
            }),
            verbose,
        );
    } else {
        println!("repaired {}/android", root.display());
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
        super::repair_android_shell(&root, false, false).unwrap();
        assert_eq!(std::fs::read(&icon).unwrap(), b"custom icon");
        assert_eq!(
            std::fs::read(android.join("keystore.properties")).unwrap(),
            b"private signing"
        );
        assert!(
            std::fs::read_to_string(android.join("app/build.gradle.kts"))
                .unwrap()
                .contains("generated/mpJniLibs")
        );
        std::fs::remove_dir_all(root).unwrap();
    }
}
