//! Project naming helpers producing valid Java package ids, Cargo package
//! names, and Rust type identifiers.

/// `com.mindpalace.my_game` style application id.
///
/// Android rejects a `namespace` whose segments are not valid Java
/// identifiers, so hyphens become underscores here (the Cargo package name
/// keeps them).
pub fn app_id(name: &str) -> String {
    let segment: String = name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let segment = segment.trim_matches('_').to_owned();
    let segment = if segment.is_empty() {
        "game".to_owned()
    } else {
        segment
    };
    let segment = if segment.chars().next().is_some_and(|ch| ch.is_ascii_digit()) {
        format!("g{segment}")
    } else {
        segment
    };
    format!("com.mindpalace.{segment}")
}

/// Lower-case, hyphen-separated Cargo/package name.
pub fn package_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('-').to_owned();
    if trimmed.is_empty() {
        "game".to_owned()
    } else if needs_prefix(&trimmed) {
        format!("game-{trimmed}")
    } else {
        trimmed
    }
}

/// Directory-name form of the package (used for the `namespace`).
pub fn namespace(name: &str) -> String {
    app_id(name)
}

/// Convert a project display name into a valid UpperCamelCase Rust identifier.
pub(crate) fn ident_for(name: &str) -> String {
    let mut ident = String::new();
    for run in name
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|run| !run.is_empty())
    {
        let all_upper = run.bytes().any(|b| b.is_ascii_uppercase())
            && !run.bytes().any(|b| b.is_ascii_lowercase());
        for (index, ch) in run.chars().enumerate() {
            ident.push(if index == 0 {
                ch.to_ascii_uppercase()
            } else if all_upper {
                ch.to_ascii_lowercase()
            } else {
                ch
            });
        }
    }
    if ident.is_empty() {
        "Game".to_owned()
    } else if needs_prefix(&ident) || reserved_plugin_ident(&ident) {
        format!("Game{ident}")
    } else {
        ident
    }
}

fn reserved_plugin_ident(ident: &str) -> bool {
    matches!(
        ident,
        "GamePlugin"
            | "GameApp"
            | "ScriptConfig"
            | "ScriptPlugin"
            | "Color"
            | "GpuBackend"
            | "LoadOp"
            | "TextureFormat"
            | "Camera3D"
            | "DepthOps3D"
            | "DirectionalLight"
            | "DrawItem3D"
            | "DrawList3D"
            | "MaterialId"
            | "ObjectUniform"
            | "Renderer3D"
            | "RenderStage"
            | "FrameContext"
            | "Stage3d"
            | "RefCell"
            | "SlicePhase"
            | "SliceState"
            | "SaveError"
            | "VersionedSave"
            | "StorageRequest"
            | "AdRequest"
            | "AdKind"
            | "AdEventReply"
            | "AdEventKind"
            | "StableId"
            | "FixedStage"
            | "TouchPhase"
            | "Result"
            | "Ok"
            | "Option"
            | "Box"
            | "Some"
            | "None"
            | "String"
            | "Vec"
    )
}

fn needs_prefix(s: &str) -> bool {
    s.as_bytes()[0].is_ascii_digit()
        || "as break const continue crate else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while async await dyn abstract become box do final macro override priv typeof unsized virtual yield try gen test build deps examples incremental"
            .split_ascii_whitespace()
            .any(|k| k == s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifiers_normalize_uppercase_runs_and_preserve_mixed_case() {
        for (name, expected) in [
            ("FARSHORE", "Farshore"),
            ("IRON_GATE", "IronGate"),
            ("myGame", "MyGame"),
            ("XMLParser", "XMLParser"),
            ("SELF", "GameSelf"),
            ("123", "Game123"),
            ("", "Game"),
            ("Colorful", "Colorful"),
            ("Plugin", "Plugin"),
            ("GAMEPLUGIN", "Gameplugin"),
            ("Default", "Default"),
            ("Gameapp", "Gameapp"),
        ] {
            assert_eq!(ident_for(name), expected);
        }
    }

    #[test]
    fn plugin_identifiers_reserve_only_normalized_template_collisions() {
        for ident in "GamePlugin GameApp ScriptConfig ScriptPlugin Color GpuBackend LoadOp TextureFormat Camera3D DepthOps3D DirectionalLight DrawItem3D DrawList3D MaterialId ObjectUniform Renderer3D RenderStage FrameContext Stage3d RefCell SlicePhase SliceState SaveError VersionedSave StorageRequest AdRequest AdKind AdEventReply AdEventKind StableId FixedStage TouchPhase Result Ok Option Box Some None String Vec"
            .split_ascii_whitespace()
        {
            assert_eq!(ident_for(ident), format!("Game{ident}"));
        }
        for (name, ident, package) in [
            ("GAME_PLUGIN", "GameGamePlugin", "game-plugin"),
            ("GAME_APP", "GameGameApp", "game-app"),
            ("COLOR", "GameColor", "color"),
            ("SCRIPT_PLUGIN", "GameScriptPlugin", "script-plugin"),
            ("SLICE_STATE", "GameSliceState", "slice-state"),
            ("STAGE3D", "GameStage3d", "stage3d"),
        ] {
            assert_eq!(ident_for(name), ident);
            assert_eq!(package_name(name), package);
            assert_eq!(
                app_id(name),
                format!("com.mindpalace.{}", name.to_ascii_lowercase())
            );
        }
    }

    #[test]
    fn scaffold_names_are_valid_for_java_and_rust() {
        for n in ["123 game", "match", "Self", "---"] {
            assert!(crate::manifest::validate_game_id(&app_id(n)).is_ok());
            assert!(!needs_prefix(&package_name(n)));
            assert!(!needs_prefix(&ident_for(n)));
        }
    }
}
