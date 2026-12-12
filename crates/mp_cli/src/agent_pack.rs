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

/// Version of the shipped skill pack.
///
/// Bump whenever a reference or `SKILL.md` gains, loses or renames guidance.
/// `mp doctor --json` reports it, so an agent can tell a stale project-local
/// pack from the pack the current binary would write.
pub const SKILL_PACK_VERSION: u32 = 11;

/// FNV-1a 64-bit digest of every pack file, hex encoded.
///
/// FNV keeps `mp_cli` dependency-free while still giving a stable token: the
/// same bytes always hash the same, on every host, with no ordering concerns
/// because [`PACK`] order is fixed at compile time.
pub fn api_digest() -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for (relative, body) in PACK {
        for byte in relative.as_bytes().iter().chain(body.as_bytes()) {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    format!("{hash:016x}")
}

/// Total bytes of every pack file, used by the context-budget tests.
#[cfg(test)]
pub fn pack_bytes() -> usize {
    PACK.iter()
        .map(|(relative, body)| relative.len() + body.len())
        .sum()
}

/// Bytes of the `references/*.md` files only.
#[cfg(test)]
pub fn references_bytes() -> usize {
    PACK.iter()
        .filter(|(relative, _)| relative.contains("/references/"))
        .map(|(_, body)| body.len())
        .sum()
}

/// Every pack entry as `(relative path, byte length)`.
#[cfg(test)]
pub fn pack_sizes() -> Vec<(&'static str, usize)> {
    PACK.iter()
        .map(|(relative, body)| (*relative, body.len()))
        .collect()
}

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

    #[test]
    fn api_digest_is_stable_and_versioned() {
        let digest = api_digest();
        assert_eq!(digest.len(), 16, "{digest}");
        assert!(digest.chars().all(|c| c.is_ascii_hexdigit()), "{digest}");
        assert_eq!(digest, api_digest(), "same bytes must hash the same");
        let version = std::hint::black_box(SKILL_PACK_VERSION);
        assert!(version >= 9, "pack version must not regress");
    }

    #[test]
    fn pack_sizes_cover_every_entry() {
        let sizes = pack_sizes();
        assert_eq!(sizes.len(), PACK.len());
        assert_eq!(
            pack_bytes(),
            PACK.iter().map(|(r, b)| r.len() + b.len()).sum::<usize>()
        );
        assert!(references_bytes() > 0);
        assert!(references_bytes() < pack_bytes());
    }
}
