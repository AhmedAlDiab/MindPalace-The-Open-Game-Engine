//! Token-lean scaffold pack: writes the `.agents/skills/mindpalace/`
//! progressive-disclosure pack into every `mp new` project. Content lives
//! in `templates/skills/**` (written as-is, no templating beyond the root
//! AGENTS name) so it stays reviewable next to the code it documents.

use std::path::Path;

use crate::CliError;

/// (relative path under the project, template body)
const PACK: [(&str, &str); 6] = [
    (
        ".agents/skills/mindpalace/SKILL.md",
        include_str!("../templates/skills/SKILL.md"),
    ),
    (
        ".agents/skills/mindpalace/references/rust-api.md",
        include_str!("../templates/skills/references/rust-api.md"),
    ),
    (
        ".agents/skills/mindpalace/references/scene-and-ui.md",
        include_str!("../templates/skills/references/scene-and-ui.md"),
    ),
    (
        ".agents/skills/mindpalace/references/audio-and-fx.md",
        include_str!("../templates/skills/references/audio-and-fx.md"),
    ),
    (
        ".agents/skills/mindpalace/references/play-services.md",
        include_str!("../templates/skills/references/play-services.md"),
    ),
    (
        ".agents/skills/mindpalace/references/android-release.md",
        include_str!("../templates/skills/references/android-release.md"),
    ),
];

/// Root agent-instructions template (`{name}` + snapshot schema URL substituted).
pub const ROOT_AGENTS_TEMPLATE: &str = include_str!("../templates/skills/agents-root.md");

/// Write the skill pack (not the root file — that stays in `project`).
pub fn write_skill_pack(root: &Path) -> Result<(), CliError> {
    for (relative, body) in PACK {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| {
                CliError::asset(format!("could not create {}: {error}", parent.display()))
            })?;
        }
        std::fs::write(&path, body).map_err(|error| {
            CliError::asset(format!("could not write {}: {error}", path.display()))
        })?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pack_writes_all_references_and_skills_route() {
        let dir = std::env::temp_dir().join(format!("mp-agent-pack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        match write_skill_pack(&dir) {
            Ok(()) => {}
            Err(error) => panic!("write_skill_pack failed: {}", error.message),
        }
        for (relative, _) in PACK {
            assert!(dir.join(relative).is_file(), "missing {relative}");
        }
        let skill =
            std::fs::read_to_string(dir.join(".agents/skills/mindpalace/SKILL.md")).unwrap();
        for reference in [
            "rust-api.md",
            "scene-and-ui.md",
            "audio-and-fx.md",
            "play-services.md",
            "android-release.md",
        ] {
            assert!(
                skill.contains(reference),
                "SKILL.md must route to {reference}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
