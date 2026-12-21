//! Token-lean scaffold pack: writes the `.agents/skills/mindpalace/`
//! progressive-disclosure pack into every `mp new` project. Content lives
//! in `templates/skills/**` (written as-is, no templating beyond the root
//! AGENTS name) so it stays reviewable next to the code it documents.

use std::path::Path;

use crate::CliError;

/// (relative path under the project, template body). `AGENTS.md` is compared
/// by the doctor but is written by `project`, not by `write_skill_pack`.
const PACK: [(&str, &str); 7] = [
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
    (
        "AGENTS.md",
        include_str!("../templates/skills/agents-root.md"),
    ),
];

/// Root agent-instructions template (`{name}` + snapshot schema URL substituted).
pub const ROOT_AGENTS_TEMPLATE: &str = include_str!("../templates/skills/agents-root.md");

/// Version of the shipped skill pack.
///
/// Bump whenever a reference or `SKILL.md` gains, loses or renames guidance.
/// `mp doctor --json` reports it, so an agent can tell a stale project-local
/// pack from the pack the current binary would write.
pub const SKILL_PACK_VERSION: u32 = 28;

fn fnv1a<'a>(bytes: impl Iterator<Item = &'a u8>) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Normalize CRLF/CR line endings to LF so a Windows checkout and a packed
/// project compare equal to the LF templates embedded in the binary.
pub(crate) fn normalize_line_endings(bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        match bytes[index] {
            b'\r' => {
                out.push(b'\n');
                if bytes.get(index + 1) == Some(&b'\n') {
                    index += 1;
                }
            }
            byte => out.push(byte),
        }
        index += 1;
    }
    out
}

/// LF-normalize pack bytes and zero any `api_digest:` header value, so the
/// digest embedded in `SKILL.md` hashes the placeholder template.
pub(crate) fn normalize_pack_bytes(bytes: &[u8]) -> Vec<u8> {
    let mut normalized = normalize_line_endings(bytes);
    zero_digest_header(&mut normalized);
    normalized
}

fn zero_digest_header(bytes: &mut [u8]) {
    let marker = b"api_digest:";
    if bytes.len() < marker.len() {
        return;
    }
    for start in 0..=bytes.len() - marker.len() {
        if &bytes[start..start + marker.len()] != marker {
            continue;
        }
        let mut index = start + marker.len();
        while index < bytes.len() && (bytes[index] == b' ' || bytes[index] == b'\t') {
            index += 1;
        }
        let end = (index + 16).min(bytes.len());
        if end - index == 16
            && bytes[index..end]
                .iter()
                .all(|byte| byte.is_ascii_hexdigit())
        {
            bytes[index..end].fill(b'0');
        }
        return;
    }
}

/// FNV-1a fingerprint of one pack file's normalized bytes.
pub(crate) fn fingerprint_bytes(bytes: &[u8]) -> String {
    let normalized = normalize_pack_bytes(bytes);
    format!("{:016x}", fnv1a(normalized.iter()))
}

/// Canonicalize a project file before comparison. Generated `AGENTS.md`
/// substitutes only the project name and schema URL; those values are not
/// part of the shipped template contract.
pub(crate) fn canonical_file_bytes(short: &str, bytes: &[u8]) -> Vec<u8> {
    let normalized = normalize_pack_bytes(bytes);
    if short != "agents-root.md" {
        return normalized;
    }
    let text = String::from_utf8_lossy(&normalized);
    let trailing_newline = text.ends_with('\n');
    let mut canonical = text
        .lines()
        .enumerate()
        .map(|(index, line)| {
            if index == 0 && line.starts_with("# ") {
                "# {name}".to_owned()
            } else if line.starts_with("Snapshot schema: ") {
                "Snapshot schema: {SNAPSHOT_SCHEMA_URL}".to_owned()
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        .into_bytes();
    if trailing_newline {
        canonical.push(b'\n');
    }
    canonical
}

pub(crate) fn fingerprint_file(short: &str, bytes: &[u8]) -> String {
    let normalized = canonical_file_bytes(short, bytes);
    format!("{:016x}", fnv1a(normalized.iter()))
}

/// One embedded pack file: project-relative path, short name and body.
#[derive(Clone, Copy)]
pub(crate) struct PackFile {
    pub relative: &'static str,
    pub short: &'static str,
    pub body: &'static str,
}

const PACK_PREFIX: &str = ".agents/skills/mindpalace/";

/// The seven known pack files in fixed order.
pub(crate) fn pack_files() -> Vec<PackFile> {
    PACK.iter()
        .map(|(relative, body)| PackFile {
            relative,
            short: if *relative == "AGENTS.md" {
                "agents-root.md"
            } else {
                relative.strip_prefix(PACK_PREFIX).unwrap_or(relative)
            },
            body,
        })
        .collect()
}

/// FNV-1a 64-bit digest of every pack file, hex encoded.
///
/// Bodies are LF-normalized first, so the digest is stable across checkout
/// line-ending settings. [`PACK`] order is fixed at compile time.
pub fn api_digest() -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for (relative, body) in PACK {
        let normalized = normalize_pack_bytes(body.as_bytes());
        hash = fnv1a_update(hash, relative.as_bytes());
        hash = fnv1a_update(hash, &normalized);
    }
    format!("{hash:016x}")
}

/// Combined digest over `(relative path, body)` pairs in the given order.
pub(crate) fn combined_digest(entries: &[(&str, &[u8])]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for (relative, body) in entries {
        hash = fnv1a_update(hash, relative.as_bytes());
        hash = fnv1a_update(hash, &normalize_pack_bytes(body));
    }
    format!("{hash:016x}")
}

fn fnv1a_update(mut hash: u64, bytes: &[u8]) -> u64 {
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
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
        if relative == "AGENTS.md" {
            continue;
        }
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
            if relative != "AGENTS.md" {
                assert!(dir.join(relative).is_file(), "missing {relative}");
            }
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
        assert!(version >= 12, "pack version must not regress");
        let skill = PACK[0].1;
        assert!(
            skill.contains(&format!("pack_version: {SKILL_PACK_VERSION}")),
            "SKILL.md header must carry the version"
        );
        assert!(
            skill.contains(&format!("api_digest: {digest}")),
            "SKILL.md header must embed the placeholder-normalized digest"
        );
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
