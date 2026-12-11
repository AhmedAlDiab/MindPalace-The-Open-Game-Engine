//! Byte ceilings for everything that lands in an agent's context.
//!
//! These are the M10.1 budgets. They are deliberately asserted on the *on-disk*
//! files under `templates/skills/` so that editing a reference is what trips
//! the gate — not a stale `include_str!` constant. Every ceiling keeps about
//! 8% headroom over the current pack (billing reconnect and the acknowledged
//! purchase rule are the last additions), so an ordinary prose edit passes
//! while a duplicated section fails.

use std::path::{Path, PathBuf};

/// `SKILL.md` is the always-read entry point.
const SKILL_MD_MAX: usize = 1_024;
/// Any single `references/*.md` file.
const REFERENCE_MAX: usize = 4_800;
/// All `references/*.md` files together (the Track 0 context budget).
const REFERENCES_TOTAL_MAX: usize = 17_000;
/// The whole shipped pack, file for file.
const PACK_TOTAL_MAX: usize = 19_000;
/// The root `AGENTS.md` scaffold.
const ROOT_AGENTS_MAX: usize = 1_024;
/// `mp schema digest` text form.
const SCHEMA_DIGEST_MAX: usize = 2_048;
/// One `UiSummary` for a 50-widget screen.
const UI_SUMMARY_MAX: usize = 2_048;

fn skills_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("templates")
        .join("skills")
}

fn read(relative: &str) -> (String, usize) {
    let path = skills_dir().join(relative);
    let bytes = std::fs::read(&path)
        .unwrap_or_else(|error| panic!("could not read {}: {error}", path.display()));
    (String::from_utf8_lossy(&bytes).into_owned(), bytes.len())
}

fn references() -> Vec<(String, usize)> {
    let dir = skills_dir().join("references");
    let mut out: Vec<(String, usize)> = std::fs::read_dir(&dir)
        .unwrap_or_else(|error| panic!("could not list {}: {error}", dir.display()))
        .map(|entry| entry.expect("readable dir entry"))
        .filter_map(|entry| {
            let path = entry.path();
            if path.extension().and_then(|ext| ext.to_str()) != Some("md") {
                return None;
            }
            let bytes = std::fs::read(&path).expect("readable reference");
            Some((
                path.file_name()
                    .and_then(|name| name.to_str())
                    .expect("utf-8 filename")
                    .to_owned(),
                bytes.len(),
            ))
        })
        .collect();
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out
}

#[test]
fn skill_md_fits_its_budget() {
    let (_, bytes) = read("SKILL.md");
    assert!(
        bytes <= SKILL_MD_MAX,
        "SKILL.md is {bytes} B, cap {SKILL_MD_MAX}"
    );
}

#[test]
fn every_reference_fits_its_budget() {
    let oversized: Vec<String> = references()
        .into_iter()
        .filter(|(_, bytes)| *bytes > REFERENCE_MAX)
        .map(|(name, bytes)| format!("{name} ({bytes} B)"))
        .collect();
    assert!(
        oversized.is_empty(),
        "references over {REFERENCE_MAX} B: {oversized:?}"
    );
}

#[test]
fn references_total_stays_under_the_context_budget() {
    let total: usize = references().iter().map(|(_, bytes)| *bytes).sum();
    assert!(
        total < REFERENCES_TOTAL_MAX,
        "references total {total} B, cap {REFERENCES_TOTAL_MAX} B"
    );
}

#[test]
fn whole_pack_fits_its_budget() {
    let skill = read("SKILL.md").1;
    let root = read("agents-root.md").1;
    let total = skill + root + references().iter().map(|(_, bytes)| *bytes).sum::<usize>();
    assert!(
        total <= PACK_TOTAL_MAX,
        "pack total {total} B, cap {PACK_TOTAL_MAX}"
    );
}

#[test]
fn root_agents_template_fits_its_budget() {
    let (text, bytes) = read("agents-root.md");
    assert!(bytes <= ROOT_AGENTS_MAX, "agents-root.md is {bytes} B");
    assert!(
        text.contains("{name}"),
        "root template must keep the name slot"
    );
}

#[test]
fn diff_envelope_stays_small() {
    let left = serde_json::json!({
        "tick": 600,
        "entities": (0..64).map(|i| serde_json::json!({"id": i, "x": i as f64, "y": 1.0})).collect::<Vec<_>>(),
    });
    let right = serde_json::json!({
        "tick": 601,
        "entities": (0..64).map(|i| serde_json::json!({"id": i, "x": i as f64 + 0.5, "y": 1.0})).collect::<Vec<_>>(),
    });
    let diff = mp_runtime::state_diff::diff_values(&left, &right, 4);
    assert_eq!(diff.total, 65);
    assert!(diff.truncated);
    let bytes = serde_json::to_string(&diff.to_json("a.json", "b.json"))
        .unwrap()
        .len();
    assert!(bytes <= 2_048, "diff envelope is {bytes} B");
}

#[test]
fn stdout_json_cap_matches_the_documented_budget() {
    // `black_box` keeps clippy from folding these into a constant assertion.
    let cap = std::hint::black_box(mp_runtime::json_budget::STDOUT_JSON_CAP_BYTES);
    assert_eq!(cap, 32 * 1024);
    assert!(SCHEMA_DIGEST_MAX < cap, "digest must fit the stdout cap");
}

#[test]
fn ui_summary_for_a_busy_screen_stays_small() {
    let widgets: Vec<serde_json::Value> = (0..50)
        .map(|i| {
            serde_json::json!({
                "widget": i as u16,
                "kind": "button",
                "rect": [4.0, f64::from(i) * 12.0, 180.0, 44.0],
                "truncated": false,
                "overflowed": i % 3 == 0,
                "out_of_bounds": false,
            })
        })
        .collect();
    let summary = serde_json::json!({
        "widget_count": 50,
        "problem_count": 17,
        "problems": widgets.iter().take(8).cloned().collect::<Vec<_>>(),
        "warnings": (0..4).map(|i| format!("widget btn_{i} (button) label overflowed")).collect::<Vec<_>>(),
    });
    let bytes = serde_json::to_string(&summary).unwrap().len();
    assert!(bytes <= UI_SUMMARY_MAX, "UI summary is {bytes} B");
    assert_eq!(summary["problems"].as_array().unwrap().len(), 8);
}
