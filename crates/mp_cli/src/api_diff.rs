//! `mp doctor --api-diff`: read-only skill-pack drift report.
//!
//! Compares the seven known pack files in two places — the project-local pack
//! under the current directory and the engine checkout's templates — against
//! the pack embedded in this binary. No GPU or toolchain probing happens, and
//! nothing is written. Fingerprints are LF-normalized, so headerless v11
//! packs match across CRLF checkouts; complete v13 packs and v12 packs missing
//! their generated root file remain recognized by recorded version and digest.
//! Same-version content changes are reported as drift.
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::CliError;
use crate::agent_pack::{self, PackFile};

const HISTORICAL_PACK_DIGESTS: &[(u32, &str)] = &[
    (12, "45950ba1ea69508f"),
    (13, "96ccc21f5e3326a9"),
    (14, "f2b629d552020a8e"),
    (15, "8d7d5edff93c9f4a"),
    (16, "89ceb73cdc6b4682"),
    (17, "4d56ed4c5038d562"),
    (18, "3349acefc2f3f689"),
    (19, "2929876d354a8082"),
    (20, "8ed991603807e071"),
    (21, "64ebdba04971f259"),
    (22, "2529117f38b85996"),
    (23, "eb3d63b45c4a98d9"),
    (24, "a7e93f2f29e51094"),
    (25, "df437e6053a2f909"),
    (26, "f5df1ed2563de915"),
    (27, "25175eb7158038ac"),
    (28, "7e0f2f099a6639f1"),
    (29, "e0d4bf4326a7dd2b"),
    (30, "70aa7e5262779d4d"),
    (31, "35c62196fe5d401f"),
    (32, "2c5b4205d6194c68"),
    (33, "e358374612ad2af9"),
];

fn historical_digest_matches(version: Option<u32>, digest: Option<&str>) -> bool {
    digest.is_some_and(|digest| {
        HISTORICAL_PACK_DIGESTS
            .iter()
            .any(|(known_version, known)| version == Some(*known_version) && *known == digest)
    })
}

struct Target {
    status: String,
    version: Option<u32>,
    digest: Option<String>,
    present: usize,
    files: Vec<Value>,
}

pub(crate) fn run(
    path: &Path,
    json_output: bool,
    verbose: bool,
    engine_flag: Option<&Path>,
) -> Result<u8, CliError> {
    let embedded = agent_pack::pack_files();
    let embedded_digest = agent_pack::api_digest();
    let embedded_version = agent_pack::SKILL_PACK_VERSION;

    let project = diff_target(
        &embedded,
        &embedded_digest,
        mp_platform::assets::find_project_root(path).unwrap_or_else(|| path.to_path_buf()),
        TargetKind::Project,
    );
    let (engine, engine_root) = diff_engine(&embedded, &embedded_digest, engine_flag);

    let same_version_drift = (engine.version == Some(embedded_version)
        && engine.status == "different")
        || (project.version == Some(embedded_version) && project.status == "different");
    let version_drift = engine
        .version
        .is_some_and(|version| version != embedded_version)
        || project
            .version
            .is_some_and(|version| version != embedded_version);
    let drift = project.status == "different" || engine.status == "different";
    let ok = project.status == "current"
        && (engine.status == "current" || engine.status == "unavailable");

    let code = if ok {
        0
    } else if project.status == "missing" {
        crate::EXIT_ASSET
    } else {
        crate::EXIT_TOOLCHAIN
    };
    let mut report = json!({
        "ok": ok,
        "command": "doctor",
        "mode": "api-diff",
        "skill_pack_version": embedded_version,
        "api_digest": embedded_digest,
        "drift": drift,
        "same_version_drift": same_version_drift,
        "version_drift": version_drift,
        "project": target_json(&project),
        "engine": target_json(&engine),
        "engine_root": engine_root.map(|path| path.display().to_string()),
        "message": if project.status == "missing" {
            Some("No project skill pack found. Select a project created with `mp new` or restore its .agents/skills/mindpalace pack from the current engine templates.")
        } else { None },
    });

    if !ok {
        crate::failure_fields(
            &mut report,
            code,
            if code == crate::EXIT_ASSET {
                "project skill pack missing"
            } else {
                "API compatibility check failed"
            },
        );
    }
    if json_output {
        crate::print_json_with(&report, verbose);
    } else {
        println!("skill pack  v{embedded_version} ({embedded_digest})");
        print_target("project", &project);
        print_target("engine", &engine);
        if let Some(message) = report["message"].as_str() {
            println!("{message}");
        }
        if same_version_drift {
            println!("drift       same-version pack content differs from this binary");
        } else if drift {
            println!("drift       pack content differs from this binary");
        }
        println!("status      {}", if ok { "ok" } else { "FAILED" });
    }
    Ok(code)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TargetKind {
    Project,
    Engine,
}

fn diff_engine(
    embedded: &[PackFile],
    embedded_digest: &str,
    engine_flag: Option<&Path>,
) -> (Target, Option<PathBuf>) {
    let Ok(root) = crate::engine_path::resolve_engine_root(engine_flag) else {
        return (
            Target {
                status: "unavailable".to_owned(),
                version: None,
                digest: None,
                present: 0,
                files: Vec::new(),
            },
            None,
        );
    };
    let version = read_pack_version(&root.path.join("crates/mp_cli/src/agent_pack.rs"));
    let mut target = diff_target(
        embedded,
        embedded_digest,
        root.path.join("crates/mp_cli/templates/skills"),
        TargetKind::Engine,
    );
    target.version = version;
    (target, Some(root.path))
}

fn diff_target(
    embedded: &[PackFile],
    embedded_digest: &str,
    base: PathBuf,
    kind: TargetKind,
) -> Target {
    let mut files = Vec::with_capacity(embedded.len());
    let mut bodies: Vec<(&str, Vec<u8>)> = Vec::new();
    let mut present = 0usize;
    let mut version = None;
    for file in embedded {
        let path = match kind {
            TargetKind::Project => base.join(file.relative),
            TargetKind::Engine => base.join(file.short),
        };
        match std::fs::read(&path) {
            Ok(bytes) => {
                present += 1;
                if file.short == "SKILL.md" {
                    version = parse_pack_version(&bytes);
                }
                let digest = agent_pack::fingerprint_file(file.short, &bytes);
                let expected = agent_pack::fingerprint_bytes(file.body.as_bytes());
                bodies.push((
                    file.relative,
                    agent_pack::canonical_file_bytes(file.short, &bytes),
                ));
                files.push(json!({
                    "file": file.short,
                    "status": if digest == expected { "same" } else { "different" },
                    "digest": digest,
                }));
            }
            Err(_) => files.push(json!({
                "file": file.short,
                "status": "missing",
                "digest": Value::Null,
            })),
        }
    }
    let digest = if present == embedded.len() && bodies.len() == embedded.len() {
        let entries: Vec<(&str, &[u8])> = bodies
            .iter()
            .map(|(relative, body)| (*relative, body.as_slice()))
            .collect();
        Some(agent_pack::combined_digest(&entries))
    } else {
        None
    };
    let skill_present = bodies
        .iter()
        .filter(|(relative, _)| *relative != "AGENTS.md")
        .count();
    let legacy_digest = if kind == TargetKind::Project && skill_present == embedded.len() - 1 {
        let entries: Vec<(&str, &[u8])> = bodies
            .iter()
            .filter(|(relative, _)| *relative != "AGENTS.md")
            .map(|(relative, body)| (*relative, body.as_slice()))
            .collect();
        Some(agent_pack::combined_digest(&entries))
    } else {
        None
    };
    let historical_full_match = historical_digest_matches(version, digest.as_deref());
    // A historical six-file pack is valid only when its seventh generated root
    // file is absent.  If that file exists and differs, report drift instead of
    // allowing the legacy digest to hide a current-file edit.
    let historical_legacy_match = historical_digest_matches(version, legacy_digest.as_deref())
        && files
            .iter()
            .find(|file| file["file"] == "agents-root.md")
            .is_some_and(|file| file["status"] == "missing");
    let status = if present == 0 || (kind == TargetKind::Project && skill_present == 0) {
        "missing"
    } else if digest.as_deref() == Some(embedded_digest)
        || historical_full_match
        || historical_legacy_match
    {
        "current"
    } else {
        "different"
    };
    Target {
        status: status.to_owned(),
        version,
        digest,
        present,
        files,
    }
}

fn target_json(target: &Target) -> Value {
    json!({
        "status": target.status,
        "version": target.version,
        "digest": target.digest,
        "present": target.present,
        "files": target.files,
    })
}

fn print_target(label: &str, target: &Target) {
    println!(
        "{label:<11} {} ({}/{} files)",
        target.status,
        target.present,
        target.files.len()
    );
}

/// Pack version recorded in a checkout's `agent_pack.rs`, if it parses.
fn read_pack_version(path: &Path) -> Option<u32> {
    let text = std::fs::read_to_string(path).ok()?;
    let marker = "pub const SKILL_PACK_VERSION: u32 = ";
    let start = text.find(marker)? + marker.len();
    text[start..]
        .chars()
        .take_while(|ch| ch.is_ascii_digit())
        .collect::<String>()
        .parse()
        .ok()
}

/// Version header in a pack `SKILL.md` (`pack_version: 12`); headerless
/// packs (v11 and earlier) return `None`.
fn parse_pack_version(bytes: &[u8]) -> Option<u32> {
    let text = String::from_utf8_lossy(bytes);
    for line in text.lines().take(20) {
        let line = line.trim().trim_start_matches("<!--").trim();
        for key in ["mp_skill_pack:", "pack_version:", "skill_pack_version:"] {
            if let Some(rest) = line.strip_prefix(key) {
                return rest
                    .trim()
                    .chars()
                    .take_while(|ch| ch.is_ascii_digit())
                    .collect::<String>()
                    .parse()
                    .ok();
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn historical_pack_digests_require_their_recorded_version() {
        assert!(historical_digest_matches(
            Some(19),
            Some("2929876d354a8082")
        ));
        assert!(historical_digest_matches(
            Some(20),
            Some("8ed991603807e071")
        ));
        assert!(!historical_digest_matches(
            Some(20),
            Some("4d56ed4c5038d562")
        ));
        assert!(!historical_digest_matches(
            Some(19),
            Some("8ed991603807e071")
        ));
        assert!(historical_digest_matches(
            Some(17),
            Some("4d56ed4c5038d562")
        ));
        assert!(!historical_digest_matches(
            Some(18),
            Some("4d56ed4c5038d562")
        ));
        assert!(historical_digest_matches(
            Some(16),
            Some("89ceb73cdc6b4682")
        ));
        assert!(historical_digest_matches(
            Some(12),
            Some("45950ba1ea69508f")
        ));
        assert!(historical_digest_matches(
            Some(13),
            Some("96ccc21f5e3326a9")
        ));
        assert!(!historical_digest_matches(
            Some(13),
            Some("45950ba1ea69508f")
        ));
        assert!(!historical_digest_matches(
            Some(12),
            Some("96ccc21f5e3326a9")
        ));
        assert!(!historical_digest_matches(
            Some(14),
            Some("96ccc21f5e3326a9")
        ));
    }

    #[test]
    fn crlf_and_lf_packs_fingerprint_equal() {
        assert_eq!(
            agent_pack::fingerprint_bytes(b"a\r\nb\r\n"),
            agent_pack::fingerprint_bytes(b"a\nb\n")
        );
    }

    #[test]
    fn headerless_pack_has_no_version_but_headered_pack_does() {
        assert_eq!(parse_pack_version(b"# routing\n"), None);
        assert_eq!(parse_pack_version(b"pack_version: 12\n"), Some(12));
        assert_eq!(
            parse_pack_version(b"<!-- mp_skill_pack: 16 api_digest: x -->\n"),
            Some(16)
        );
        assert_eq!(
            parse_pack_version(b"---\nname: mindpalace\n---\n<!-- mp_skill_pack: 17 -->\n"),
            Some(17)
        );
    }
}
