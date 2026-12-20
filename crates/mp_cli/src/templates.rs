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

use std::path::{Path, PathBuf};

use crate::CliError;

mod fingerprints;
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
    (
        "app/src/main/res/xml/file_paths.xml",
        "app/src/main/res/xml/file_paths.xml",
    ),
    ("keystore.properties.example", "keystore.properties.example"),
];

/// Java sources: `(template name, class file name)`.
pub const JAVA_FILES: &[(&str, &str)] = &[
    ("MainActivity.java", "MainActivity.java"),
    ("EngineShim.java", "EngineShim.java"),
    ("EventIds.java", "EventIds.java"),
    ("StorageCrypto.java", "StorageCrypto.java"),
    ("InputBridgeHelper.java", "InputBridgeHelper.java"),
    ("ScreenshotHelper.java", "ScreenshotHelper.java"),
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
        "ads-common/java/AdLifecycle.java",
        "app/src/features/ads-common/java/__PACKAGE_PATH__/AdLifecycle.java",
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
fn file_paths() -> &'static str {
    include_str!("../templates/android/app/src/main/res/xml/file_paths.xml")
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
fn input_bridge_helper() -> &'static str {
    include_str!("../templates/android/app/src/main/java/InputBridgeHelper.java")
}

fn screenshot_helper() -> &'static str {
    include_str!("../templates/android/app/src/main/java/ScreenshotHelper.java")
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
        "ads-common/java/AdLifecycle.java" => {
            include_str!("../templates/android/app/src/features/ads-common/java/AdLifecycle.java")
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
        "app/src/main/res/xml/file_paths.xml" => file_paths(),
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
        "InputBridgeHelper.java" => input_bridge_helper(),
        "ScreenshotHelper.java" => screenshot_helper(),
        "AdBridge.java" => ad_bridge(),
        "BillingBridge.java" => billing_bridge(),
        "GamesBridge.java" => games_bridge(),
        "ConsentBridge.java" => consent_bridge(),
        other => unreachable!("no Java template for {other}"),
    }
}

/// Replace the scaffold tokens.
pub fn render(text: &str, package: &str, app_id: &str, label: &str, project: &str) -> String {
    let package_path = package.replace('.', "/");
    let replacements = [
        ("__PACKAGE_PATH__", package_path.as_str()),
        ("__PACKAGE__", package),
        ("__APP_ID__", app_id),
        ("__APP_LABEL__", label),
        ("__PROJECT_NAME__", project),
    ];
    let mut output = String::with_capacity(text.len());
    let mut cursor = 0;
    while cursor < text.len() {
        if let Some((token, value)) = replacements
            .iter()
            .find(|(token, _)| text[cursor..].starts_with(token))
        {
            if matches!(*token, "__APP_ID__" | "__APP_LABEL__" | "__PROJECT_NAME__") {
                output.push_str(&escape_template_value(text, cursor, value));
            } else {
                output.push_str(value);
            }
            cursor += token.len();
        } else {
            let ch = text[cursor..]
                .chars()
                .next()
                .expect("cursor is on a char boundary");
            output.push(ch);
            cursor += ch.len_utf8();
        }
    }
    output
}

fn escape_template_value(template: &str, index: usize, value: &str) -> String {
    if in_xml_attribute(template, index) {
        return escape_xml_attribute(value);
    }
    escape_kotlin_string(value)
}

fn in_xml_attribute(template: &str, index: usize) -> bool {
    let prefix = &template[..index];
    let Some(open) = prefix.rfind('<') else {
        return false;
    };
    if prefix[open..].contains('>') {
        return false;
    }
    let tag = &prefix[open..];
    tag.rfind('=').is_some_and(|equals| {
        let tail = &tag[equals + 1..];
        tail.contains('"') || tail.contains('\'')
    })
}

fn escape_kotlin_string(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '\\' => escaped.push_str("\\\\"),
            '"' => escaped.push_str("\\\""),
            '$' => escaped.push_str("\\$"),
            '\n' => escaped.push_str("\\n"),
            '\r' => escaped.push_str("\\r"),
            '\t' => escaped.push_str("\\t"),
            ch if ch.is_control() => escaped.push_str(&format!("\\u{:04x}", ch as u32)),
            ch => escaped.push(ch),
        }
    }
    escaped
}

fn escape_xml_attribute(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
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

struct ManagedFile {
    path: PathBuf,
    label: String,
    bytes: Vec<u8>,
}

pub(crate) struct ShellOptions<'a> {
    pub package: &'a str,
    pub app_id: &'a str,
    pub label: &'a str,
    pub project: &'a str,
    pub preserve_icons: bool,
    pub dry_run: bool,
    pub force: bool,
    pub namespace: Option<&'a str>,
}

/// Write the whole `android/` shell under `root`.
pub fn write_android_shell(
    root: &Path,
    package: &str,
    app_id: &str,
    label: &str,
    project: &str,
) -> Result<(), CliError> {
    write_shell(
        root,
        ShellOptions {
            package,
            app_id,
            label,
            project,
            preserve_icons: false,
            dry_run: false,
            force: true,
            namespace: None,
        },
    )
    .map(|_| ())
}

pub(crate) fn write_shell(
    root: &Path,
    options: ShellOptions<'_>,
) -> Result<fingerprints::ShellReport, CliError> {
    let ShellOptions {
        package,
        app_id,
        label,
        project,
        preserve_icons,
        dry_run,
        force,
        namespace,
    } = options;
    for id in [package, app_id, namespace.unwrap_or(package)] {
        crate::manifest::validate_game_id(id)?;
    }
    if label
        .chars()
        .any(|c| c < ' ' || matches!(c, '\u{fffe}' | '\u{ffff}'))
    {
        return Err(CliError::validation(
            "invalid XML character in Android label",
        ));
    }
    let android = root.join("android");
    let mut plan = Vec::new();
    for (relative, bytes) in WRAPPER_FILES {
        plan.push(ManagedFile {
            path: android.join(relative),
            label: android.join(relative).display().to_string(),
            bytes: bytes.to_vec(),
        });
    }
    for (relative, bytes) in DEFAULT_ICON_FILES {
        if !preserve_icons || !android.join(relative).exists() {
            plan.push(ManagedFile {
                path: android.join(relative),
                label: android.join(relative).display().to_string(),
                bytes: bytes.to_vec(),
            });
        }
    }
    for (relative, destination) in ANDROID_FILES {
        let path = android.join(destination);
        let mut file = managed_rendered(
            &path,
            template_for(relative),
            package,
            app_id,
            label,
            project,
        );
        if *relative == "app/build.gradle.kts" {
            let rendered = String::from_utf8(file.bytes).expect("Gradle template is UTF-8");
            file.bytes = rendered
                .replace(
                    &format!("namespace = \"{package}\""),
                    &format!("namespace = \"{}\"", namespace.unwrap_or(package)),
                )
                .into_bytes();
        }
        plan.push(file);
    }

    let java_dir = android
        .join("app/src/main/java")
        .join(package.replace('.', "/"));
    for (name, file) in JAVA_FILES {
        let path = java_dir.join(file);
        plan.push(managed_rendered(
            &path,
            java_for(name),
            package,
            app_id,
            label,
            project,
        ));
    }
    for (relative, destination) in FEATURE_FILES {
        let path =
            android.join(destination.replace("__PACKAGE_PATH__", &package.replace('.', "/")));
        plan.push(managed_rendered(
            &path,
            feature_template(relative),
            package,
            app_id,
            label,
            project,
        ));
    }
    for file in &mut plan {
        if let Ok(relative) = file.path.strip_prefix(root) {
            file.label = relative.to_string_lossy().replace('\\', "/");
        }
    }

    let previous = fingerprints::read(&android)?;
    let mut report = fingerprints::ShellReport::default();
    for file in &plan {
        let existing = match std::fs::read(&file.path) {
            Ok(bytes) => Some(bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => {
                return Err(CliError::asset(format!(
                    "could not read {}: {error}",
                    file.path.display()
                )));
            }
        };
        if existing.as_deref() != Some(file.bytes.as_slice()) {
            report.changed_files.push(file.label.clone());
            if let Some(existing) = existing {
                if previous.get(&file.label) == Some(&fingerprints::digest(&file.path, &existing)) {
                    report.upgraded.push(file.label.clone());
                } else {
                    report.user_modified.push(file.label.clone());
                }
            }
        }
    }
    if !force && !report.user_modified.is_empty() {
        report.blocked = true;
        return Ok(report);
    }
    let metadata = fingerprints::metadata(&plan)?;
    let metadata_path = android.join(".mp-shell.json");
    if std::fs::read(&metadata_path).ok().as_deref() != Some(metadata.as_slice()) {
        report.changed_files.push("android/.mp-shell.json".into());
    }
    if !dry_run {
        for file in &plan {
            if !report.changed_files.contains(&file.label) {
                continue;
            }
            if let Some(parent) = file.path.parent() {
                std::fs::create_dir_all(parent).map_err(|error| {
                    CliError::asset(format!("could not create {}: {error}", parent.display()))
                })?;
            }
            std::fs::write(&file.path, &file.bytes).map_err(|error| {
                CliError::asset(format!("could not write {}: {error}", file.path.display()))
            })?;
            #[cfg(unix)]
            if file.path.ends_with("gradlew") {
                use std::os::unix::fs::PermissionsExt;
                let _ =
                    std::fs::set_permissions(&file.path, std::fs::Permissions::from_mode(0o755));
            }
        }
        std::fs::write(&metadata_path, metadata).map_err(|error| {
            CliError::asset(format!(
                "could not write {}: {error}",
                metadata_path.display()
            ))
        })?;
    }
    Ok(report)
}

fn managed_rendered(
    path: &Path,
    template: &str,
    package: &str,
    app_id: &str,
    label: &str,
    project: &str,
) -> ManagedFile {
    let text = render(template, package, app_id, label, project);
    ManagedFile {
        label: path.display().to_string(),
        path: path.to_path_buf(),
        bytes: text.into_bytes(),
    }
}

/// `mp_host.json` contents for a data-only project.
pub fn host_json(scene: &str, seed: u64) -> String {
    format!("{{\n  \"scene\": \"{scene}\",\n  \"seed\": {seed}\n}}\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_package_and_xml_fail_before_creating_shell() {
        let root = std::env::temp_dir().join(format!("mp-invalid-shell-{}", std::process::id()));
        for (package, label) in [
            ("com.class.game", "Game"),
            ("com.example.game", "bad\0label"),
        ] {
            assert!(
                write_android_shell(&root, package, "com.example.game", label, "game").is_err()
            );
            assert!(!root.exists());
        }
    }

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

    #[test]
    fn dry_run_reports_missing_files_without_creating_anything() {
        let root = std::env::temp_dir().join(format!("mp-shell-dry-run-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let changed = write_shell(
            &root,
            ShellOptions {
                package: "org.example.game",
                app_id: "org.example.game",
                label: "Game",
                project: "game",
                preserve_icons: true,
                dry_run: true,
                force: false,
                namespace: None,
            },
        )
        .unwrap();
        assert!(!changed.changed_files.is_empty());
        assert!(!root.exists());
    }

    #[test]
    fn substitutions_are_escaped_once_for_kotlin_and_xml_contexts() {
        let rendered = render(
            "rootProject.name = \"__PROJECT_NAME___android\"\nval label = \"__APP_LABEL__\"\n<app label=\"__APP_ID__\" title=\"__APP_LABEL__\"/>",
            "com.example.game",
            "com.example.\"app&",
            "Name \"Q\" $value __PACKAGE__",
            "Game \"A\" $name __PACKAGE__",
        );
        assert!(
            rendered.contains("rootProject.name = \"Game \\\"A\\\" \\$name __PACKAGE___android\"")
        );
        assert!(rendered.contains("val label = \"Name \\\"Q\\\" \\$value __PACKAGE__\""));
        assert!(
            rendered.contains("<app label=\"com.example.&quot;app&amp;\""),
            "{rendered}"
        );
        assert!(rendered.contains("title=\"Name &quot;Q&quot; $value __PACKAGE__\""));
    }
}
