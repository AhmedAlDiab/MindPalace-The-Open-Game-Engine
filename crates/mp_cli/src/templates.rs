//! Embedded Android shell written by `mp new`.
//!
//! The templates are plain text files compiled into the CLI with
//! `include_str!`. Tokens (`__PACKAGE__`, `__APP_ID__`, `__APP_LABEL__`,
//! `__PROJECT_NAME__`) are replaced when the shell is written, so the generated
//! project looks hand-written.
//!
//! The Java files sit flat under `templates/android/app/src/main/java/` and are
//! written into the package directory, because `include_str!` cannot carry a
//! directory keyed by the package name.

use std::path::Path;

use crate::CliError;

mod repair;
pub use repair::repair_android_shell;

/// `(template path, destination relative to the android/ directory)`.
pub const ANDROID_FILES: &[(&str, &str)] = &[
    ("settings.gradle.kts", "settings.gradle.kts"),
    ("build.gradle.kts", "build.gradle.kts"),
    // `android.useAndroidX=true` (and the JVM heap) live here; a scaffold
    // without it cannot configure an AndroidX dependency.
    ("gradle.properties", "gradle.properties"),
    ("app/build.gradle.kts", "app/build.gradle.kts"),
    ("app/proguard-rules.pro", "app/proguard-rules.pro"),
    (
        "app/src/main/AndroidManifest.xml",
        "app/src/main/AndroidManifest.xml",
    ),
    (
        "app/src/main/res/values/themes.xml",
        "app/src/main/res/values/themes.xml",
    ),
    (
        "app/src/main/res/xml/backup_rules.xml",
        "app/src/main/res/xml/backup_rules.xml",
    ),
    (
        "app/src/main/res/xml/data_extraction_rules.xml",
        "app/src/main/res/xml/data_extraction_rules.xml",
    ),
    ("keystore.properties.example", "keystore.properties.example"),
];

/// Java sources: `(template name, class file name)`.
pub const JAVA_FILES: &[(&str, &str)] = &[
    ("MainActivity.java", "MainActivity.java"),
    ("EngineShim.java", "EngineShim.java"),
    ("EventIds.java", "EventIds.java"),
    ("StorageCrypto.java", "StorageCrypto.java"),
    ("AdBridge.java", "AdBridge.java"),
    ("BillingBridge.java", "BillingBridge.java"),
    ("GamesBridge.java", "GamesBridge.java"),
    ("ConsentBridge.java", "ConsentBridge.java"),
];

/// Feature-gated sources. The path starts with the feature directory, so the
/// Gradle shell can add `src/features/<flag>/java` only when its flag is on.
pub const FEATURE_FILES: &[(&str, &str)] = &[
    (
        "admob/AndroidManifest.xml",
        "app/src/features/admob/AndroidManifest.xml",
    ),
    (
        "admob/java/AdMobAdapter.java",
        "app/src/features/admob/java/__PACKAGE_PATH__/AdMobAdapter.java",
    ),
    (
        "ads-common/java/ConsentAdapter.java",
        "app/src/features/ads-common/java/__PACKAGE_PATH__/ConsentAdapter.java",
    ),
    (
        "billing/AndroidManifest.xml",
        "app/src/features/billing/AndroidManifest.xml",
    ),
    (
        "billing/java/BillingAdapter.java",
        "app/src/features/billing/java/__PACKAGE_PATH__/BillingAdapter.java",
    ),
    (
        "levelplay/AndroidManifest.xml",
        "app/src/features/levelplay/AndroidManifest.xml",
    ),
    (
        "levelplay/java/LevelPlayAdapter.java",
        "app/src/features/levelplay/java/__PACKAGE_PATH__/LevelPlayAdapter.java",
    ),
    (
        "levelplay/res/values/strings.xml",
        "app/src/features/levelplay/res/values/strings.xml",
    ),
    (
        "playgames/AndroidManifest.xml",
        "app/src/features/playgames/AndroidManifest.xml",
    ),
    (
        "playgames/java/PlayGamesAdapter.java",
        "app/src/features/playgames/java/__PACKAGE_PATH__/PlayGamesAdapter.java",
    ),
];

fn settings() -> &'static str {
    include_str!("../templates/android/settings.gradle.kts")
}
fn root_build() -> &'static str {
    include_str!("../templates/android/build.gradle.kts")
}
fn gradle_properties() -> &'static str {
    include_str!("../templates/android/gradle.properties")
}
fn app_build() -> &'static str {
    include_str!("../templates/android/app/build.gradle.kts")
}
fn proguard() -> &'static str {
    include_str!("../templates/android/app/proguard-rules.pro")
}
fn manifest() -> &'static str {
    include_str!("../templates/android/app/src/main/AndroidManifest.xml")
}
fn themes() -> &'static str {
    include_str!("../templates/android/app/src/main/res/values/themes.xml")
}
fn backup_rules() -> &'static str {
    include_str!("../templates/android/app/src/main/res/xml/backup_rules.xml")
}
fn extraction_rules() -> &'static str {
    include_str!("../templates/android/app/src/main/res/xml/data_extraction_rules.xml")
}
fn keystore_example() -> &'static str {
    include_str!("../templates/android/keystore.properties.example")
}
fn main_activity() -> &'static str {
    include_str!("../templates/android/app/src/main/java/MainActivity.java")
}
fn engine_shim() -> &'static str {
    include_str!("../templates/android/app/src/main/java/EngineShim.java")
}
fn event_ids() -> &'static str {
    include_str!("../templates/android/app/src/main/java/EventIds.java")
}
fn storage_crypto() -> &'static str {
    include_str!("../templates/android/app/src/main/java/StorageCrypto.java")
}
fn ad_bridge() -> &'static str {
    include_str!("../templates/android/app/src/main/java/AdBridge.java")
}
fn billing_bridge() -> &'static str {
    include_str!("../templates/android/app/src/main/java/BillingBridge.java")
}
fn games_bridge() -> &'static str {
    include_str!("../templates/android/app/src/main/java/GamesBridge.java")
}
fn consent_bridge() -> &'static str {
    include_str!("../templates/android/app/src/main/java/ConsentBridge.java")
}
fn feature_template(relative: &str) -> &'static str {
    match relative {
        "admob/AndroidManifest.xml" => {
            include_str!("../templates/android/app/src/features/admob/AndroidManifest.xml")
        }
        "admob/java/AdMobAdapter.java" => {
            include_str!("../templates/android/app/src/features/admob/java/AdMobAdapter.java")
        }
        "ads-common/java/ConsentAdapter.java" => {
            include_str!(
                "../templates/android/app/src/features/ads-common/java/ConsentAdapter.java"
            )
        }
        "billing/AndroidManifest.xml" => {
            include_str!("../templates/android/app/src/features/billing/AndroidManifest.xml")
        }
        "billing/java/BillingAdapter.java" => {
            include_str!("../templates/android/app/src/features/billing/java/BillingAdapter.java")
        }
        "levelplay/AndroidManifest.xml" => {
            include_str!("../templates/android/app/src/features/levelplay/AndroidManifest.xml")
        }
        "levelplay/java/LevelPlayAdapter.java" => {
            include_str!(
                "../templates/android/app/src/features/levelplay/java/LevelPlayAdapter.java"
            )
        }
        "levelplay/res/values/strings.xml" => {
            include_str!("../templates/android/app/src/features/levelplay/res/values/strings.xml")
        }
        "playgames/AndroidManifest.xml" => {
            include_str!("../templates/android/app/src/features/playgames/AndroidManifest.xml")
        }
        "playgames/java/PlayGamesAdapter.java" => {
            include_str!(
                "../templates/android/app/src/features/playgames/java/PlayGamesAdapter.java"
            )
        }
        other => unreachable!("no feature template for {other}"),
    }
}

fn template_for(relative: &str) -> &'static str {
    match relative {
        "settings.gradle.kts" => settings(),
        "build.gradle.kts" => root_build(),
        "gradle.properties" => gradle_properties(),
        "app/build.gradle.kts" => app_build(),
        "app/proguard-rules.pro" => proguard(),
        "app/src/main/AndroidManifest.xml" => manifest(),
        "app/src/main/res/values/themes.xml" => themes(),
        "app/src/main/res/xml/backup_rules.xml" => backup_rules(),
        "app/src/main/res/xml/data_extraction_rules.xml" => extraction_rules(),
        "keystore.properties.example" => keystore_example(),
        other => unreachable!("no template for {other}"),
    }
}

fn java_for(name: &str) -> &'static str {
    match name {
        "MainActivity.java" => main_activity(),
        "EngineShim.java" => engine_shim(),
        "EventIds.java" => event_ids(),
        "StorageCrypto.java" => storage_crypto(),
        "AdBridge.java" => ad_bridge(),
        "BillingBridge.java" => billing_bridge(),
        "GamesBridge.java" => games_bridge(),
        "ConsentBridge.java" => consent_bridge(),
        other => unreachable!("no Java template for {other}"),
    }
}

/// Replace the scaffold tokens.
pub fn render(text: &str, package: &str, app_id: &str, label: &str, project: &str) -> String {
    text.replace("__PACKAGE__", package)
        .replace("__PACKAGE_PATH__", &package.replace('.', "/"))
        .replace("__APP_ID__", app_id)
        .replace("__APP_LABEL__", label)
        .replace("__PROJECT_NAME__", project)
}

/// Gradle wrapper files written byte-for-byte (the jar is binary).
const WRAPPER_FILES: &[(&str, &[u8])] = &[
    ("gradlew", include_bytes!("../templates/android/gradlew")),
    (
        "gradlew.bat",
        include_bytes!("../templates/android/gradlew.bat"),
    ),
    (
        "gradle/wrapper/gradle-wrapper.jar",
        include_bytes!("../templates/android/gradle/wrapper/gradle-wrapper.jar"),
    ),
    (
        "gradle/wrapper/gradle-wrapper.properties",
        include_bytes!("../templates/android/gradle/wrapper/gradle-wrapper.properties"),
    ),
];

/// Default adaptive launcher icons. The manifest references
/// `@mipmap/ic_launcher`, so a generated shell without these cannot be linked
/// by aapt2.
const DEFAULT_ICON_FILES: &[(&str, &[u8])] = &[
    (
        "app/src/main/res/drawable/ic_launcher_foreground.png",
        include_bytes!("../templates/android/app/src/main/res/drawable/ic_launcher_foreground.png"),
    ),
    (
        "app/src/main/res/mipmap-anydpi-v26/ic_launcher.xml",
        include_bytes!("../templates/android/app/src/main/res/mipmap-anydpi-v26/ic_launcher.xml"),
    ),
    (
        "app/src/main/res/mipmap-anydpi-v26/ic_launcher_round.xml",
        include_bytes!(
            "../templates/android/app/src/main/res/mipmap-anydpi-v26/ic_launcher_round.xml"
        ),
    ),
    (
        "app/src/main/res/mipmap-xxhdpi/ic_launcher.png",
        include_bytes!("../templates/android/app/src/main/res/mipmap-xxhdpi/ic_launcher.png"),
    ),
    (
        "app/src/main/res/mipmap-xxhdpi/ic_launcher_round.png",
        include_bytes!("../templates/android/app/src/main/res/mipmap-xxhdpi/ic_launcher_round.png"),
    ),
    (
        "app/src/main/res/values/ic_launcher_background.xml",
        include_bytes!("../templates/android/app/src/main/res/values/ic_launcher_background.xml"),
    ),
];

fn write_bytes(android: &Path, relative: &str, bytes: &[u8]) -> Result<(), CliError> {
    let path = android.join(relative);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| {
            CliError::asset(format!("could not create {}: {error}", parent.display()))
        })?;
    }
    std::fs::write(&path, bytes)
        .map_err(|error| CliError::asset(format!("could not write {}: {error}", path.display())))
}

/// Write the Gradle wrapper so the generated shell builds without a system
/// Gradle install.
fn write_wrapper(android: &Path) -> Result<(), CliError> {
    for (relative, bytes) in WRAPPER_FILES {
        write_bytes(android, relative, bytes)?;
        #[cfg(unix)]
        if relative.ends_with("gradlew") {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(
                android.join(relative),
                std::fs::Permissions::from_mode(0o755),
            );
        }
    }
    Ok(())
}

/// Write the whole `android/` shell under `root`.
pub fn write_android_shell(
    root: &Path,
    package: &str,
    app_id: &str,
    label: &str,
    project: &str,
) -> Result<(), CliError> {
    write_shell(root, package, app_id, label, project, false)
}

fn write_shell(
    root: &Path,
    package: &str,
    app_id: &str,
    label: &str,
    project: &str,
    preserve_icons: bool,
) -> Result<(), CliError> {
    let android = root.join("android");
    write_wrapper(&android)?;
    for (relative, bytes) in DEFAULT_ICON_FILES {
        if !preserve_icons || !android.join(relative).exists() {
            write_bytes(&android, relative, bytes)?;
        }
    }
    for (relative, destination) in ANDROID_FILES {
        let path = android.join(destination);
        write_rendered(
            &path,
            template_for(relative),
            package,
            app_id,
            label,
            project,
        )?;
    }

    let java_dir = android
        .join("app/src/main/java")
        .join(package.replace('.', "/"));
    for (name, file) in JAVA_FILES {
        write_rendered(
            &java_dir.join(file),
            java_for(name),
            package,
            app_id,
            label,
            project,
        )?;
    }
    for (relative, destination) in FEATURE_FILES {
        let path =
            android.join(destination.replace("__PACKAGE_PATH__", &package.replace('.', "/")));
        write_rendered(
            &path,
            feature_template(relative),
            package,
            app_id,
            label,
            project,
        )?;
    }
    Ok(())
}

fn write_rendered(
    path: &Path,
    template: &str,
    package: &str,
    app_id: &str,
    label: &str,
    project: &str,
) -> Result<(), CliError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| {
            CliError::asset(format!("could not create {}: {error}", parent.display()))
        })?;
    }
    let text = render(template, package, app_id, label, project);
    std::fs::write(path, text)
        .map_err(|error| CliError::asset(format!("could not write {}: {error}", path.display())))
}

/// `mp_host.json` contents for a data-only project.
pub fn host_json(scene: &str, seed: u64) -> String {
    format!("{{\n  \"scene\": \"{scene}\",\n  \"seed\": {seed}\n}}\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generated_shell_seeds_launcher_icons() {
        let root = std::env::temp_dir().join(format!("mp-templates-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        match write_android_shell(
            &root,
            "com.example.game",
            "com.example.game",
            "Game",
            "game",
        ) {
            Ok(()) => {}
            Err(error) => panic!("shell failed: {}", error.message),
        }
        let res = root.join("android/app/src/main/res");
        assert!(res.join("mipmap-anydpi-v26/ic_launcher.xml").is_file());
        assert!(
            res.join("mipmap-anydpi-v26/ic_launcher_round.xml")
                .is_file()
        );
        assert!(res.join("values/ic_launcher_background.xml").is_file());
        assert!(res.join("drawable/ic_launcher_foreground.png").is_file());
        let png = std::fs::read(res.join("mipmap-xxhdpi/ic_launcher.png")).unwrap();
        assert_eq!(&png[1..4], b"PNG");
        let _ = std::fs::remove_dir_all(&root);
    }
}
