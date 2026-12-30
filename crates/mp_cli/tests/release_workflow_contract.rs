//! Contract tests for `.github/workflows/release.yml` and `scripts/install.{sh,ps1}`.

use std::collections::BTreeSet;
use std::path::Path;

fn repo_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
}

fn read(rel: &str) -> String {
    let path = repo_root().join(rel);
    std::fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("read {}: {e}", path.display()))
        .replace("\r\n", "\n")
}

fn pinned_uses(workflow: &str) -> BTreeSet<String> {
    workflow
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim().trim_start_matches('-').trim();
            let rest = trimmed.strip_prefix("uses:")?;
            Some(
                rest.split_whitespace()
                    .next()
                    .unwrap_or_default()
                    .trim_matches(['"', '\''])
                    .to_owned(),
            )
        })
        .collect()
}

#[derive(Default)]
struct JobSpec {
    contents_perm: Option<String>,
    uses: Vec<String>,
}

fn parse_release_jobs(workflow: &str) -> std::collections::BTreeMap<String, JobSpec> {
    let mut jobs = std::collections::BTreeMap::new();
    let mut in_jobs = false;
    let mut current_job: Option<String> = None;
    let mut in_perms = false;
    for line in workflow.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if indent == 0 {
            in_jobs = trimmed == "jobs:";
            current_job = None;
            in_perms = false;
            continue;
        }
        if !in_jobs {
            continue;
        }
        if indent == 2
            && let Some(name) = trimmed.strip_suffix(':')
        {
            current_job = Some(name.to_owned());
            jobs.entry(name.to_owned()).or_insert_with(JobSpec::default);
            in_perms = false;
            continue;
        }
        let Some(job_name) = current_job.as_ref() else {
            continue;
        };
        let spec = jobs.get_mut(job_name).unwrap();
        if indent == 4 {
            in_perms = trimmed == "permissions:";
        } else if in_perms
            && indent == 6
            && let Some(val) = trimmed.strip_prefix("contents:")
        {
            spec.contents_perm = Some(val.trim().to_owned());
        }
        let stripped = trimmed.trim_start_matches('-').trim();
        if let Some(rest) = stripped.strip_prefix("uses:") {
            let action = rest
                .split_whitespace()
                .next()
                .unwrap_or_default()
                .trim_matches(['"', '\'']);
            spec.uses.push(action.to_owned());
        }
    }
    jobs
}

#[test]
fn release_workflow_pins_only_verified_ci_actions_and_covers_all_targets() {
    let ci = read(".github/workflows/ci.yml");
    let release = read(".github/workflows/release.yml");
    let ci_actions = pinned_uses(&ci);
    let release_actions = pinned_uses(&release);
    assert!(!release_actions.is_empty(), "release.yml has no actions");
    for action in &release_actions {
        let Some((_name, sha)) = action.split_once('@') else {
            panic!("unpinned action in release.yml: {action}");
        };
        assert_eq!(sha.len(), 40, "action SHA must be 40 chars: {action}");
        assert!(
            ci_actions.contains(action),
            "release.yml action `{action}` is not verified in ci.yml"
        );
    }
    let jobs = parse_release_jobs(&release);
    for write_job in ["prepare", "build-linux", "build", "publish"] {
        let spec = jobs
            .get(write_job)
            .unwrap_or_else(|| panic!("release.yml missing job `{write_job}`"));
        assert_eq!(
            spec.contents_perm.as_deref(),
            Some("write"),
            "job `{write_job}` must declare permissions.contents: write"
        );
    }
    let publish_crates = jobs
        .get("publish-crates")
        .expect("release.yml missing job `publish-crates`");
    assert_ne!(
        publish_crates.contents_perm.as_deref(),
        Some("write"),
        "publish-crates must not request contents: write"
    );
    for checkout_job in ["build-linux", "build", "publish-crates"] {
        let spec = jobs.get(checkout_job).unwrap();
        assert!(
            spec.uses.iter().any(|u| {
                u.strip_prefix("actions/checkout@").is_some_and(|sha| {
                    sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit())
                })
            }),
            "job `{checkout_job}` must run a SHA-pinned actions/checkout step"
        );
    }
    for required in [
        "permissions:\n  contents: read",
        "linux-x64",
        "windows-x64",
        "macos-arm64",
        "os: macos-15",
        "x86_64-unknown-linux-gnu",
        "x86_64-pc-windows-msvc",
        "aarch64-apple-darwin",
        "SHA256SUMS.txt",
        "GH_REPO: ${{ github.repository }}",
        "LICENSE-APACHE",
        "LICENSE-MIT",
        "cargo build --release --locked -p mindpalace-cli --bin mp",
        "build-linux:",
        "runs-on: ubuntu-24.04",
        "container: ubuntu:22.04",
        "GLIBC_2.35",
        "publish-crates:",
        "CARGO_REGISTRY_TOKEN",
        "bash scripts/publish-crates.sh --publish",
        "bash scripts/publish-crates.sh --check-parity --strict",
        "needs: [build, build-linux]",
        "needs: [build, build-linux, publish-crates]",
        "--clobber",
        "--draft=false",
        "--verify-tag",
        "missing checksum for",
    ] {
        assert!(
            release.contains(required),
            "release.yml missing `{required}`"
        );
    }
    let retired_runners: Vec<String> = ["14", "13", "12"]
        .into_iter()
        .map(|v| format!("macos-{v}"))
        .chain(
            ["ubuntu-20.04", "windows-2019"]
                .into_iter()
                .map(str::to_owned),
        )
        .collect();
    for retired in &retired_runners {
        assert!(
            !release.contains(retired.as_str()),
            "release.yml must not reference retired runner `{retired}`"
        );
        assert!(
            !ci.contains(retired.as_str()),
            "ci.yml must not reference retired runner `{retired}`"
        );
    }
    assert!(
        release.matches("--clobber").count() >= 2,
        "release.yml must pass --clobber for build archives and SHA256SUMS.txt"
    );
    assert!(
        release.matches("GH_REPO: ${{ github.repository }}").count() >= 3,
        "release.yml must set GH_REPO in prepare, build, and publish jobs"
    );
    assert!(
        release.matches("LICENSE-APACHE").count() >= 2,
        "release.yml must bundle LICENSE-APACHE in both Unix and Windows archives"
    );
    assert!(
        release.matches("LICENSE-MIT").count() >= 2,
        "release.yml must bundle LICENSE-MIT in both Unix and Windows archives"
    );
}

#[test]
fn installer_scripts_target_public_repo_and_verify_checksums() {
    let sh = read("scripts/install.sh");
    assert!(sh.contains("AhmedAlDiab/MindPalace-The-Open-Game-Engine"));
    assert!(sh.contains("MP_REPO"));
    assert!(sh.contains("SHA256SUMS.txt"));
    assert!(sh.contains("sha256sum"));
    assert!(sh.contains("shasum -a 256"));
    assert!(!sh.contains("/releases/latest/download"));
    assert!(sh.contains("/releases/download/"));

    let ps1 = read("scripts/install.ps1");
    assert!(ps1.contains("AhmedAlDiab/MindPalace-The-Open-Game-Engine"));
    assert!(ps1.contains("MP_REPO"));
    assert!(ps1.contains("SHA256SUMS.txt"));
    assert!(ps1.contains("Get-FileHash"));
    assert!(ps1.contains("SHA256"));
    assert!(!ps1.contains("/releases/latest/download"));
    assert!(ps1.contains("/releases/download/"));
}
