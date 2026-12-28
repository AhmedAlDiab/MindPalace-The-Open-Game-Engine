//! Contract for the publishable docs tree.
//!
//! `scripts/sync-public.ps1` and `scripts/sync-wiki.ps1` copy `docs/` and the
//! root documents verbatim, so a link that points nowhere, an internal file
//! that leaks into a public page, or a page the wiki map forgot ships broken.
//! These checks run with `cargo test --workspace` in the engine **and** in the
//! published mirror: checks of the dev-only sync scripts are skipped there,
//! while the link, leak and CI-gate checks still run.

use std::path::{Path, PathBuf};

#[path = "docs_contract/golden_corpus.rs"]
mod golden_corpus;
#[path = "docs_contract/m1154.rs"]
mod m1154;
#[path = "docs_contract/m121.rs"]
mod m121;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

/// The public README: `docs/README.public.md` in the engine checkout, published
/// as `README.md` at the mirror root.
fn public_readme() -> Option<PathBuf> {
    for candidate in ["docs/README.public.md", "README.md"] {
        let path = repo_root().join(candidate);
        if path.is_file() {
            return Some(path);
        }
    }
    None
}

/// The dev-only wiki sync script, absent from the public mirror.
fn wiki_script() -> PathBuf {
    repo_root().join("scripts").join("sync-wiki.ps1")
}

fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

/// Every `.md` under `docs/` except the public README (published as `README.md`).
fn docs_pages() -> Vec<String> {
    let dir = repo_root().join("docs");
    let mut pages: Vec<String> = std::fs::read_dir(&dir)
        .unwrap_or_else(|error| panic!("read {}: {error}", dir.display()))
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("md"))
        .filter(|path| {
            !matches!(
                path.file_name().and_then(|name| name.to_str()),
                Some("README.public.md" | "AGENTS.public.md")
            )
        })
        .filter_map(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .map(str::to_owned)
        })
        .collect();
    pages.sort();
    assert!(!pages.is_empty(), "docs/ has no publishable pages");
    pages
}

/// Markdown reference definitions, including `<destination>` and optional titles.
fn reference_definitions(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.lines().filter_map(|line| {
        let (label, rest) = line.trim_start().strip_prefix('[')?.split_once("]:")?;
        let rest = rest.trim_start();
        let destination = if let Some(angled) = rest.strip_prefix('<') {
            angled.split_once('>')?.0
        } else {
            rest.split_whitespace().next()?
        };
        Some((label, destination))
    })
}

/// Inline links, reference-style link destinations and HTML image sources.
fn link_targets(text: &str) -> Vec<String> {
    let mut targets = Vec::new();
    let mut rest = text;
    while let Some(open) = rest.find("](") {
        rest = &rest[open + 2..];
        let Some(close) = rest.find(')') else { break };
        targets.push(rest[..close].trim().to_owned());
        rest = &rest[close + 1..];
    }
    let mut rest = text;
    while let Some(open) = rest.find("src=\"") {
        rest = &rest[open + 5..];
        let Some(close) = rest.find('"') else { break };
        targets.push(rest[..close].trim().to_owned());
        rest = &rest[close + 1..];
    }
    targets.extend(reference_definitions(text).map(|(_, url)| url.to_owned()));
    targets
}

#[test]
fn changelog_release_references_target_the_public_repository() {
    const RELEASES: &str =
        "https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/releases/tag";
    let changelog = read(&repo_root().join("CHANGELOG.md"));
    let mut checked = Vec::new();
    for (version, url) in reference_definitions(&changelog) {
        if version.starts_with(|ch: char| ch.is_ascii_digit()) {
            assert_eq!(url, format!("{RELEASES}/v{version}"), "[{version}]");
            checked.push(version);
        }
    }
    assert!(
        checked.contains(&"0.1.0"),
        "missing [0.1.0] release reference"
    );
    let sample = "[guide][g]\n[g]: <docs/example guide.md> \"guide\"";
    assert_eq!(link_targets(sample), ["docs/example guide.md"]);
}

fn is_relative(target: &str) -> bool {
    !target.is_empty()
        && !target.starts_with('#')
        && !target.starts_with('<')
        && !target.contains("://")
        && !target.starts_with("mailto:")
}

fn resolve(doc_dir: &Path, target: &str) -> PathBuf {
    let bare = target.split(['#', '?']).next().unwrap_or(target);
    if let Some(root_rel) = bare.strip_prefix('/') {
        return repo_root().join(root_rel);
    }
    doc_dir.join(bare)
}

#[test]
fn every_relative_link_in_public_docs_resolves() {
    let mut broken = Vec::new();
    let mut checked = 0;
    for relative in docs_pages() {
        let path = repo_root().join("docs").join(&relative);
        let text = read(&path);
        let dir = path.parent().expect("docs page has a parent").to_path_buf();
        for target in link_targets(&text) {
            if !is_relative(&target) {
                continue;
            }
            checked += 1;
            if !resolve(&dir, &target).exists() {
                broken.push(format!("docs/{relative}: {target}"));
            }
        }
    }
    for root_doc in ["CONTRIBUTING.md", "CHANGELOG.md", "SECURITY.md"] {
        let path = repo_root().join(root_doc);
        if !path.exists() {
            continue;
        }
        for target in link_targets(&read(&path)) {
            if !is_relative(&target) {
                continue;
            }
            checked += 1;
            if !repo_root()
                .join(target.split('#').next().unwrap_or(&target))
                .exists()
            {
                broken.push(format!("{root_doc}: {target}"));
            }
        }
    }
    // The README is published at the mirror root, so its `docs/...` targets are
    // resolved from the repo root rather than from `docs/`.
    if let Some(readme) = public_readme() {
        for target in link_targets(&read(&readme)) {
            if !is_relative(&target) {
                continue;
            }
            checked += 1;
            if !repo_root()
                .join(target.split('#').next().unwrap_or(&target))
                .exists()
            {
                broken.push(format!("{}: {target}", readme.display()));
            }
        }
    }
    assert!(checked > 0, "no relative links found; the scan is broken");
    assert!(
        broken.is_empty(),
        "unresolved links:\n{}",
        broken.join("\n")
    );
}

/// PowerShell `key = "value"` pair on a single line.
fn quoted_after<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    let start = line.find(key)? + key.len();
    let rest = &line[start..];
    let open = rest.find('"')? + 1;
    let rest = &rest[open..];
    let close = rest.find('"')?;
    Some(&rest[..close])
}

fn page_map(script: &str) -> Vec<(String, String)> {
    script
        .lines()
        .filter_map(|line| {
            let source = quoted_after(line, "Source = ")?;
            let page = quoted_after(line, "Page = ")?;
            Some((source.to_owned(), page.to_owned()))
        })
        .collect()
}

fn slug_map(script: &str) -> Vec<(String, String)> {
    let start = script
        .find("$slugMap = @{")
        .expect("sync-wiki.ps1 keeps a $slugMap block")
        + "$slugMap = @{".len();
    let rest = &script[start..];
    let end = rest
        .find("\r\n}")
        .or_else(|| rest.find("\n}"))
        .unwrap_or(rest.len());
    rest[..end]
        .lines()
        .filter_map(|line| {
            let source = line.trim_start().strip_prefix('"')?;
            let close = source.find('"')?;
            let file = &source[..close];
            let slug = source[close..].split('"').nth(2)?;
            Some((file.to_owned(), slug.to_owned()))
        })
        .collect()
}

#[test]
fn every_docs_page_is_mapped_into_the_wiki() {
    // `sync-wiki.ps1` is dev-only: the public mirror ships `docs/` but not the
    // script that generates the wiki, so there is no map to check there.
    let wiki_script = wiki_script();
    if !wiki_script.is_file() {
        return;
    }
    let script = read(&wiki_script);
    let map = page_map(&script);
    let slugs = slug_map(&script);
    assert!(!slugs.is_empty(), "slug map is empty");

    let mut missing = Vec::new();
    for page in docs_pages() {
        if !map.iter().any(|(source, _)| *source == page) {
            missing.push(format!("page map: {page}"));
        }
        if !slugs.iter().any(|(source, _)| *source == page) {
            missing.push(format!("slug map: {page}"));
        }
    }
    assert!(
        missing.is_empty(),
        "unmapped pages:\n{}",
        missing.join("\n")
    );

    let mut wrong = Vec::new();
    for (source, page) in &map {
        let expected = if source == "README.public.md" {
            "Home.md".to_owned()
        } else {
            match slugs.iter().find(|(file, _)| file == source) {
                Some((_, slug)) => format!("{slug}.md"),
                None => {
                    wrong.push(format!("{source}: no slug"));
                    continue;
                }
            }
        };
        if *page != expected {
            wrong.push(format!("{source}: page {page}, expected {expected}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "page/slug mismatch:\n{}",
        wrong.join("\n")
    );
}

#[test]
fn every_wiki_page_comes_from_docs_and_appears_in_the_sidebar() {
    let wiki_script = wiki_script();
    if !wiki_script.is_file() {
        return;
    }
    let script = read(&wiki_script);
    let mut missing = Vec::new();
    for (source, page) in page_map(&script) {
        let path = repo_root().join("docs").join(&source);
        if !path.exists() {
            missing.push(format!("{page} <- docs/{source}"));
        }
    }
    for (_, slug) in slug_map(&script) {
        if !script.contains(&format!("({slug})")) {
            missing.push(format!("sidebar: {slug}"));
        }
    }
    assert!(
        missing.is_empty(),
        "wiki map problems:\n{}",
        missing.join("\n")
    );
}

#[test]
fn public_docs_never_link_internal_documents() {
    // Fragments, not whole names: `scripts/sync-public.ps1` refuses to publish a
    // tree that contains an internal document name, and this guard has to name
    // them. Joined at runtime, neither half trips that scan.
    const INTERNAL: &[(&str, &str)] = &[
        ("Code_", "Indexer.md"),
        ("Code_", "Review.md"),
        ("ARCHITECTURE_", "PLAN"),
        ("Core_", "Idea.md"),
        ("walk", "through.md"),
        ("ENGINE_", "INDEX.md"),
        ("../", "AGENTS.md"),
    ];
    let mut leaks = Vec::new();
    for relative in docs_pages() {
        let text = read(&repo_root().join("docs").join(&relative));
        for (head, tail) in INTERNAL {
            let token = format!("{head}{tail}");
            if text.contains(&token) {
                leaks.push(format!("docs/{relative}: {token}"));
            }
        }
    }
    assert!(
        leaks.is_empty(),
        "internal docs leaked:\n{}",
        leaks.join("\n")
    );
}

#[test]
fn readme_links_every_public_docs_page() {
    let path = public_readme().expect("a public README exists");
    let readme = read(&path);
    let targets: std::collections::BTreeSet<String> = link_targets(&readme)
        .into_iter()
        .map(|t| {
            t.split(['#', '?'])
                .next()
                .unwrap_or(&t)
                .trim_start_matches("./")
                .to_owned()
        })
        .collect();
    let missing: Vec<String> = docs_pages()
        .into_iter()
        .filter(|page| !targets.contains(&format!("docs/{page}")) && !targets.contains(page))
        .collect();
    assert!(
        missing.is_empty(),
        "README does not link: {}",
        missing.join(", ")
    );
}

#[derive(Default)]
struct CiStep {
    name: String,
    uses: Option<String>,
    body: String,
    continue_on_error: bool,
}

#[derive(Default)]
struct CiJob {
    id: String,
    steps: Vec<CiStep>,
    raw: String,
}

fn parse_ci_jobs(workflow: &str) -> Vec<CiJob> {
    let mut jobs: Vec<CiJob> = Vec::new();
    let mut in_jobs = false;
    let mut in_steps = false;
    let mut step_indent: Option<usize> = None;
    for line in workflow.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            if let Some(job) = jobs.last_mut() {
                job.raw.push('\n');
                if in_steps && let Some(step) = job.steps.last_mut() {
                    step.body.push('\n');
                }
            }
            continue;
        }
        let indent = line.len() - line.trim_start().len();
        if indent == 0 {
            in_jobs = trimmed == "jobs:";
            in_steps = false;
            step_indent = None;
            continue;
        }
        if !in_jobs {
            continue;
        }
        if indent == 2
            && let Some(name) = trimmed.strip_suffix(':')
        {
            jobs.push(CiJob {
                id: name.to_owned(),
                ..Default::default()
            });
            in_steps = false;
            step_indent = None;
            continue;
        }
        let Some(job) = jobs.last_mut() else {
            continue;
        };
        job.raw.push_str(line);
        job.raw.push('\n');
        if indent == 4 && trimmed == "steps:" {
            in_steps = true;
            step_indent = None;
            continue;
        }
        if indent == 4 && trimmed != "steps:" {
            in_steps = false;
            step_indent = None;
            continue;
        }
        if !in_steps {
            continue;
        }
        if trimmed.starts_with("- ") && (step_indent.is_none() || step_indent == Some(indent)) {
            step_indent = Some(indent);
            let mut step = CiStep::default();
            let first = trimmed.trim_start_matches("- ").trim();
            step.body.push_str(first);
            step.body.push('\n');
            if let Some(v) = first.strip_prefix("name:") {
                step.name = v.trim().to_owned();
            } else if let Some(v) = first.strip_prefix("uses:") {
                step.uses = Some(v.trim().to_owned());
            } else if first == "continue-on-error: true" {
                step.continue_on_error = true;
            }
            job.steps.push(step);
            continue;
        }
        if let Some(step) = job.steps.last_mut() {
            step.body.push_str(line);
            step.body.push('\n');
            if let Some(v) = trimmed.strip_prefix("name:") {
                if step.name.is_empty() {
                    step.name = v.trim().to_owned();
                }
            } else if let Some(v) = trimmed.strip_prefix("uses:") {
                if step.uses.is_none() {
                    step.uses = Some(v.trim().to_owned());
                }
            } else if trimmed == "continue-on-error: true" {
                step.continue_on_error = true;
            }
        }
    }
    jobs
}

#[test]
fn ci_workflow_runs_the_documented_gates() {
    let path = repo_root().join(".github").join("workflows").join("ci.yml");
    let workflow = read(&path);
    let jobs = parse_ci_jobs(&workflow);
    assert!(!jobs.is_empty(), "ci.yml parsed zero jobs");
    let find_job = |id: &str| {
        jobs.iter()
            .find(|j| j.id == id)
            .unwrap_or_else(|| panic!("ci.yml missing job `{id}`"))
    };

    // Every required gate must live inside a real step NOT marked continue-on-error: true.
    let assert_blocking_step = |needle: &str| {
        let mut matched_any = false;
        for job in &jobs {
            for step in &job.steps {
                if step.body.contains(needle) {
                    matched_any = true;
                    assert!(
                        !step.continue_on_error,
                        "gate `{needle}` in job `{}` step `{}` must not be continue-on-error: true",
                        job.id, step.name
                    );
                }
            }
        }
        assert!(matched_any, "ci.yml has no step containing `{needle}`");
    };
    for required_step in [
        "cargo fmt --all -- --check",
        "cargo clippy --workspace --all-targets --locked",
        "cargo check --workspace --all-targets --locked",
        "cargo test --workspace --locked",
        "cargo test -p mindpalace-cli --test docs_contract --locked",
        "cargo check -q -p mindpalace-android --features admob,levelplay --locked",
        "cargo run -q -p mindpalace-cli --release --locked -- new",
        "cargo run -q -p mindpalace-cli --release --locked -- sim",
        "taiki-e/install-action@",
        "tool: cargo-ndk",
        "cargo ndk -t arm64-v8a --platform 27 check --locked",
        "ndk;28.2.13676358",
        "rustup target add aarch64-linux-android",
        "libasound2-dev",
        // Headless `mp bench`/`mp snap` need a Vulkan ICD on a GPU-less runner.
        "mesa-vulkan-drivers",
        "$PSNativeCommandUseErrorActionPreference = $false",
        "cargo run -q -p mindpalace-cli --locked -- build android --release --apk --json examples/m2_arcade",
        "error_class",
        "release_signing",
        "debug-fallback",
        "ed1947465865795a",
        "f55156021c8928ca",
        "04f1d8d81584f121",
        "cargo test -p mindpalace-physics-2d --test physics_integration --locked",
        "cargo test -p mindpalace-script --test determinism --locked",
        "cargo ndk -t arm64-v8a --platform 27 check --locked -p mp_player --features",
        "JAVA_HOME_21_X64",
        "MP_REQUIRE_JAVA: \"1\"",
        "RUSTDOCFLAGS: \"--cfg docsrs -D warnings\"",
        "cargo doc --no-deps --locked --all-features",
        "cargo doc --no-deps --locked -p mindpalace-android --features admob,play-billing,play-games",
        "cargo doc --no-deps --locked --target wasm32-unknown-unknown -p mindpalace-web",
        "bash scripts/publish-crates.sh --dry-run",
        "bash scripts/publish-crates.sh --check-parity",
    ] {
        assert_blocking_step(required_step);
    }
    // Only the diagnostic Vulkan ICD listing step may set continue-on-error: true.
    for job in &jobs {
        for step in &job.steps {
            if step.continue_on_error {
                assert!(
                    step.name.contains("Vulkan ICD"),
                    "unexpected continue-on-error: true in job `{}` step `{}`",
                    job.id,
                    step.name
                );
            }
        }
    }
    for job_id in [
        "quality",
        "android-signing",
        "msrv",
        "determinism",
        "android-ndk-check",
        "web-wasm",
        "publish-and-docs",
    ] {
        let _ = find_job(job_id);
    }
    for required in [
        "windows-latest",
        "ubuntu-24.04",
        "CI_TOOLCHAIN: \"1.100.1\"",
        "toolchain: \"1.96.0\"",
        "cancel-in-progress: true",
        "timeout-minutes:",
        "contents: read",
        "toolchain: [\"1.96.0\", \"1.100.1\"]",
    ] {
        assert!(
            workflow.contains(required),
            "ci.yml is missing `{required}`"
        );
    }
    for forbidden in ["pull_request_target", "workflow_run", "secrets."] {
        assert!(
            !workflow.contains(forbidden),
            "ci.yml contains `{forbidden}`"
        );
    }
    assert_eq!(workflow.matches("permissions:").count(), 1);
}

#[test]
fn every_action_is_pinned_to_a_commit() {
    let workflow = read(&repo_root().join(".github/workflows/ci.yml"));
    let mut checked = 0;
    for line in workflow.lines() {
        let Some((key, value)) = line.trim_start().trim_start_matches('-').split_once(':') else {
            continue;
        };
        if key.trim() != "uses" {
            continue;
        }
        checked += 1;
        let action = value
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .trim_matches(['\'', '"']);
        assert!(
            action.split_once('@').is_some_and(|(name, sha)| {
                !name.is_empty() && sha.len() == 40 && sha.bytes().all(|b| b.is_ascii_hexdigit())
            }),
            "ci.yml action must use a 40-character commit SHA: {line}"
        );
    }
    assert!(checked > 0, "no actions found in ci.yml");
}

#[test]
fn public_mirror_publishes_the_ci_workflow_and_security_policy() {
    // Both trees must carry the policy and the workflow. Only the engine has
    // the sync script whose allowlist we check here.
    for published in [".github/workflows/ci.yml", "SECURITY.md"] {
        assert!(
            repo_root().join(published).is_file(),
            "{published} is not published"
        );
    }
    let is_engine_checkout = repo_root().join("docs/README.public.md").is_file();
    if is_engine_checkout {
        let publisher = repo_root().join("scripts").join("sync-public.sh");
        assert!(
            publisher.is_file(),
            "engine checkout missing scripts/sync-public.sh"
        );
        let script = read(&publisher);
        assert!(
            script.contains("git -C \"$DEV_ROOT\" ls-files -z"),
            "sync-public.sh must enumerate tracked files"
        );
        let excluded_block = script
            .split("is_excluded()")
            .nth(1)
            .and_then(|s| s.split('}').next())
            .expect("sync-public.sh missing is_excluded() function");
        for required in ["SECURITY.md", ".github"] {
            assert!(
                !excluded_block.contains(required),
                "sync-public.sh must not exclude {required}"
            );
        }
    }
    let security = read(&repo_root().join("SECURITY.md"));
    assert!(
        security.contains("Reporting a vulnerability"),
        "SECURITY.md must explain how to report"
    );
}

#[test]
fn llms_txt_and_public_agents_bootstrap_are_valid_and_leak_free() {
    let root = repo_root();
    let llms_path = root.join("llms.txt");
    let llms = read(&llms_path);
    assert!(llms.len() < 2_048, "llms.txt is {} B >= 2048 B", llms.len());
    let crlf_len = llms.replace("\r\n", "\n").replace('\n', "\r\n").len();
    assert!(
        crlf_len < 2_048,
        "llms.txt CRLF-normalized size is {crlf_len} B >= 2048 B"
    );
    for needle in [
        "cargo install --path crates/mp_cli --locked --force",
        "mp doctor --record-engine-path",
        "mp capabilities --json",
        "mp validate",
        "mp snap",
        "--matrix --json",
        "5,000,000 B",
        "16 KB",
        "Never edit engine sources",
    ] {
        assert!(llms.contains(needle), "llms.txt missing `{needle}`");
    }

    let pub_agents = if root.join("docs/AGENTS.public.md").is_file() {
        root.join("docs/AGENTS.public.md")
    } else {
        root.join("AGENTS.md")
    };
    let agents = read(&pub_agents);
    assert!(
        agents.len() < 1_500,
        "public AGENTS.md is {} B >= 1500 B",
        agents.len()
    );
    for needle in [
        "llms.txt",
        "mp capabilities --json",
        "use nothing not listed",
        "Never edit engine sources",
    ] {
        assert!(
            agents.contains(needle),
            "public AGENTS.md missing `{needle}`"
        );
    }

    // Fragments joined at runtime so the mirror leak scan never trips on this guard.
    const FORBIDDEN: &[(&str, &str)] = &[
        ("Dev-only ", "workspace rules"),
        ("Code_", "Indexer.md"),
        ("Code_", "Review.md"),
        ("scripts/", "dk.sh"),
        ("RK8W", "704S8DR"),
        ("/ho", "me/"),
    ];
    for (label, text) in [("llms.txt", &llms), ("public AGENTS.md", &agents)] {
        for (head, tail) in FORBIDDEN {
            let forbidden = format!("{head}{tail}");
            assert!(!text.contains(&forbidden), "{label} leaked `{forbidden}`");
        }
        for target in link_targets(text) {
            if !is_relative(&target) {
                continue;
            }
            let resolved = if target == "AGENTS.md" && root.join("docs/AGENTS.public.md").is_file()
            {
                root.join("docs/AGENTS.public.md")
            } else {
                root.join(target.split('#').next().unwrap_or(&target))
            };
            assert!(resolved.exists(), "{label}: broken link `{target}`");
        }
    }
}

fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];
    let mut msg = data.to_vec();
    let bit_len = (msg.len() as u64) * 8;
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (slot, delta) in h.iter_mut().zip([a, b, c, d, e, f, g, hh]) {
            *slot = slot.wrapping_add(delta);
        }
    }
    h.iter().map(|v| format!("{v:08x}")).collect()
}

fn comma_usize(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

#[test]
fn cli_reference_matches_schema_digest_fixture() {
    let fixture = repo_root().join("crates/mp_cli/tests/fixtures/schema-digest.txt");
    let bytes = std::fs::read(&fixture).expect("read schema-digest fixture");
    let digest = sha256_hex(&bytes);
    let size_token = format!("{} bytes", comma_usize(bytes.len()));
    let cli_ref = read(&repo_root().join("docs/CLI_REFERENCE.md"));
    assert!(
        cli_ref.contains(&size_token),
        "docs/CLI_REFERENCE.md missing raw schema digest size `{size_token}`"
    );
    assert!(
        cli_ref.contains(&digest),
        "docs/CLI_REFERENCE.md missing raw schema digest SHA-256 `{digest}`"
    );
    let out_3d = std::process::Command::new(env!("CARGO_BIN_EXE_mp"))
        .args(["schema", "digest", "--3d"])
        .output()
        .expect("run mp schema digest --3d");
    assert!(
        out_3d.status.success(),
        "{}",
        String::from_utf8_lossy(&out_3d.stderr)
    );
    let normalized_3d = String::from_utf8(out_3d.stdout)
        .expect("utf8")
        .replace("\r\n", "\n");
    let bytes_3d = normalized_3d.len();
    assert!(
        bytes_3d <= 1_024,
        "mp schema digest --3d is {bytes_3d} B > 1,024 B ceiling"
    );
    let token_3d = format!("`mp schema digest --3d` is {} bytes", comma_usize(bytes_3d));
    assert!(
        cli_ref.contains(&token_3d),
        "docs/CLI_REFERENCE.md missing 3D schema digest size `{token_3d}`"
    );
}

#[test]
fn cli_reference_subcommands_cover_command_catalog() {
    let catalog = read(&repo_root().join("crates/mp_cli/src/command_catalog.rs"));
    let mut top_level = std::collections::BTreeSet::new();
    for line in catalog.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("name: \"")
            && let Some(full) = rest.split('"').next()
            && let Some(top) = full.split_whitespace().next()
        {
            top_level.insert(top.to_owned());
        }
    }
    assert!(
        !top_level.is_empty(),
        "command catalog parse returned empty"
    );
    let cli_ref = read(&repo_root().join("docs/CLI_REFERENCE.md"));
    let subcommands = cli_ref
        .split("## Subcommands")
        .nth(1)
        .expect("docs/CLI_REFERENCE.md missing `## Subcommands`");
    for cmd in top_level {
        let marker = format!("| `mp {cmd}");
        assert!(
            subcommands.contains(&marker),
            "docs/CLI_REFERENCE.md ## Subcommands missing `{marker}`"
        );
    }
}

#[test]
fn mcp_tools_schema_stays_within_context_budget() {
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_mp"))
        .args(["mcp", "--tools"])
        .output()
        .expect("run mp mcp --tools");
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let normalized = String::from_utf8(out.stdout)
        .expect("utf8")
        .replace("\r\n", "\n");
    let bytes = normalized.len();
    assert!(
        bytes <= 8_192,
        "mp mcp --tools schema is {bytes} B > 8,192 B ceiling"
    );
    let parsed: serde_json::Value = serde_json::from_str(&normalized).expect("valid JSON");
    assert_eq!(parsed.as_array().expect("tools array").len(), 10);
}

#[test]
fn publish_metadata_docs_rs_and_topological_order_stay_valid() {
    let root = repo_root();
    const PUBLISHABLE: &[(&str, &str)] = &[
        ("mindpalace-core", "mp_core"),
        ("mindpalace-platform", "mp_platform"),
        ("mindpalace-audio", "mp_audio"),
        ("mindpalace-schema", "mp_schema"),
        ("mindpalace-ecs", "mp_ecs"),
        ("mindpalace-physics-2d", "mp_physics_2d"),
        ("mindpalace-render", "mp_render"),
        ("mindpalace-ui", "mp_ui"),
        ("mindpalace-tools", "mp_tools"),
        ("mindpalace-render-2d", "mp_render_2d"),
        ("mindpalace-render-3d", "mp_render_3d"),
        ("mindpalace-runtime", "mp_runtime"),
        ("mindpalace-android", "mp_android"),
        ("mindpalace-desktop", "mp_desktop"),
        ("mindpalace-mobile-kit", "mp_mobile_kit"),
        ("mindpalace-script", "mp_script"),
        ("mindpalace-player-host", "mp_player_host"),
        ("mindpalace-runner", "mp_runner"),
        ("mindpalace-web", "mp_web"),
        ("mindpalace-cli", "mp_cli"),
    ];
    const NON_PUBLISHABLE: &[&str] = &[
        "crates/mp_player/Cargo.toml",
        "examples/m0_surface/Cargo.toml",
        "examples/m2_arcade/Cargo.toml",
        "examples/m4_hybrid_3d/Cargo.toml",
    ];

    for rel in NON_PUBLISHABLE {
        let toml_text = read(&root.join(rel));
        assert!(
            toml_text.contains("publish = false"),
            "{rel} must declare `publish = false`"
        );
    }

    let script = read(&root.join("scripts/publish-crates.sh"));
    let order_start = script
        .find("PUBLISH_ORDER=(")
        .expect("publish-crates.sh missing PUBLISH_ORDER");
    let order_end = script[order_start..]
        .find(')')
        .expect("unterminated PUBLISH_ORDER");
    let order: Vec<&str> = script[order_start + "PUBLISH_ORDER=(".len()..order_start + order_end]
        .split_whitespace()
        .collect();
    let expected_pkgs: Vec<&str> = PUBLISHABLE.iter().map(|(pkg, _)| *pkg).collect();
    assert_eq!(
        order, expected_pkgs,
        "PUBLISH_ORDER must match the canonical 20-crate topological list"
    );

    let index_of_pkg = |name: &str| order.iter().position(|c| *c == name);
    let index_of_lib = |dep: &str| PUBLISHABLE.iter().position(|(_, lib)| *lib == dep);
    let mut deps_checked = 0usize;
    for &(pkg_name, dir_name) in PUBLISHABLE {
        let manifest_path = root.join("crates").join(dir_name).join("Cargo.toml");
        let manifest = read(&manifest_path);
        assert!(
            manifest.contains(&format!("name = \"{pkg_name}\"")),
            "{dir_name}/Cargo.toml missing `name = \"{pkg_name}\"`"
        );
        for field in [
            "description =",
            "license.workspace = true",
            "repository.workspace = true",
            "homepage.workspace = true",
            "readme = \"README.md\"",
            "keywords.workspace = true",
            "include = [",
        ] {
            assert!(
                manifest.contains(field),
                "{dir_name}/Cargo.toml missing `{field}`"
            );
        }
        assert!(
            manifest.contains(&format!("documentation = \"https://docs.rs/{pkg_name}\"")),
            "{dir_name}/Cargo.toml missing docs.rs URL for {pkg_name}"
        );
        assert!(
            manifest.contains("categories.workspace = true") || manifest.contains("categories = ["),
            "{dir_name}/Cargo.toml missing categories"
        );
        assert!(
            !manifest.contains("path = \"../mp_"),
            "{dir_name}/Cargo.toml must use workspace version+path pins, not bare path deps"
        );

        let readme = read(&root.join("crates").join(dir_name).join("README.md"));
        assert!(
            readme.contains(pkg_name) && readme.contains("llms.txt") && readme.contains("/wiki"),
            "crates/{dir_name}/README.md must reference {pkg_name} and link the wiki and llms.txt"
        );
        for (head, tail) in [
            ("Code_", "Indexer.md"),
            ("Code_", "Review.md"),
            ("/ho", "me/"),
        ] {
            let leak = format!("{head}{tail}");
            assert!(
                !readme.contains(&leak),
                "crates/{dir_name}/README.md leaked `{leak}`"
            );
        }

        if pkg_name != "mindpalace-cli" {
            assert!(
                manifest.contains("[lib]") && manifest.contains(&format!("name = \"{dir_name}\"")),
                "{dir_name}/Cargo.toml must keep explicit `[lib] name = \"{dir_name}\"`"
            );
            assert!(
                manifest.contains("[package.metadata.docs.rs]"),
                "{dir_name}/Cargo.toml missing [package.metadata.docs.rs]"
            );
            assert!(
                manifest.contains("rustdoc-args = [\"--cfg\", \"docsrs\"]"),
                "{dir_name}/Cargo.toml must pin rustdoc-args = [\"--cfg\", \"docsrs\"]"
            );
            if matches!(pkg_name, "mindpalace-android" | "mindpalace-web") {
                assert!(
                    !manifest.contains("all-features = true"),
                    "{dir_name}/Cargo.toml must not set docs.rs all-features = true"
                );
            } else {
                assert!(
                    manifest.contains("all-features = true"),
                    "{dir_name}/Cargo.toml should set docs.rs all-features = true"
                );
            }
            let lib_rs = read(&root.join("crates").join(dir_name).join("src/lib.rs"));
            assert!(
                lib_rs.contains("#![deny(missing_docs)]"),
                "crates/{dir_name}/src/lib.rs missing #![deny(missing_docs)]"
            );
        }

        // Confirm every referenced workspace mp_* crate precedes this crate.
        let my_idx = index_of_pkg(pkg_name).unwrap();
        for line in manifest.lines() {
            let trimmed = line.trim();
            if let Some(dep) = trimmed
                .strip_suffix(".workspace = true")
                .or_else(|| trimmed.split_once(" = { workspace = true").map(|(k, _)| k))
                && let Some(dep_idx) = index_of_lib(dep)
            {
                deps_checked += 1;
                assert!(
                    dep_idx < my_idx,
                    "topological violation: {pkg_name} ({my_idx}) depends on {dep} ({dep_idx})"
                );
            }
        }
    }
    assert!(deps_checked > 0, "no workspace crate deps verified");
}
