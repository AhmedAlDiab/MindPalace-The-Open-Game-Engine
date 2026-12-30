//! Strict `mp_host.json` validator matching `mp_player_host::HostSettings`.

use std::path::Path;

use serde::Deserialize;

use crate::CliError;

/// Descriptor file name checked in the project root and Android assets folder.
pub(crate) const HOST_FILE: &str = "mp_host.json";

/// Android assets relative path for `mp_host.json`.
pub(crate) const ANDROID_ASSETS_HOST_FILE: &str = "android/app/src/main/assets/mp_host.json";

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum ViewportMode {
    #[default]
    Letterbox,
    EdgeToEdge,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct HostSettingsSchema {
    #[allow(dead_code)]
    scene: String,
    #[allow(dead_code)]
    seed: u64,
    #[allow(dead_code)]
    quit_on_back: bool,
    #[allow(dead_code)]
    script: Option<String>,
    #[allow(dead_code)]
    viewport_mode: ViewportMode,
}

/// Validates any present `mp_host.json` files under `project_root` using strict
/// `deny_unknown_fields` parsing matching `mp_player_host::HostSettings`.
pub(crate) fn validate_project_host_settings(project_root: &Path) -> Result<(), CliError> {
    for rel in [HOST_FILE, ANDROID_ASSETS_HOST_FILE] {
        let path = project_root.join(rel);
        if !path.is_file() {
            continue;
        }
        let text = std::fs::read_to_string(&path).map_err(|err| {
            CliError::validation(format!("could not read {}: {err}", path.display()))
        })?;
        validate_json_str(&text, &path)?;
    }
    Ok(())
}

fn validate_json_str(text: &str, path: &Path) -> Result<(), CliError> {
    serde_json::from_str::<HostSettingsSchema>(text)
        .map_err(|err| CliError::validation(format!("invalid {}: {err}", path.display())))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_valid_host_settings() {
        let path = Path::new("mp_host.json");
        validate_json_str(
            r#"{"scene":"scenes/main.scene.json","seed":7,"quit_on_back":true,"script":"scripts/main.luau","viewport_mode":"edge_to_edge"}"#,
            path,
        )
        .expect("valid host settings must pass");
        validate_json_str("{}", path).expect("empty object defaults must pass");
    }

    #[test]
    fn rejects_unknown_key_and_malformed_json() {
        let path = Path::new("mp_host.json");
        let err = validate_json_str(r#"{"scene":"scenes/main.scene.json","bogus_key":1}"#, path)
            .expect_err("unknown field must fail closed");
        assert_eq!(err.code, crate::EXIT_VALIDATION);
        assert!(
            err.message.contains("bogus_key"),
            "unexpected: {}",
            err.message
        );

        let err = validate_json_str("{not json", path).expect_err("malformed json must fail");
        assert_eq!(err.code, crate::EXIT_VALIDATION);
    }
}
