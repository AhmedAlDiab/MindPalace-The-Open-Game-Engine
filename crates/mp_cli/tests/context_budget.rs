//! Byte ceilings for everything that lands in an agent's context.
//!
//! These are the M10.1 budgets. They are deliberately asserted on the *on-disk*
//! files under `templates/skills/` so that editing a reference is what trips
//! the gate — not a stale `include_str!` constant. Every ceiling keeps about
//! 8% headroom over the current pack (billing reconnect and the acknowledged
//! purchase rule are the last additions), so an ordinary prose edit passes
//! while a duplicated section fails.

use std::path::{Path, PathBuf};

#[path = "pack_budget/mod.rs"]
mod pack_budget;

use pack_budget::{
    MIN_REFERENCES_CRLF_HEADROOM, PACK_TOTAL_MAX, REFERENCE_MAX, REFERENCES_TOTAL_MAX,
    ROOT_AGENTS_MAX, SCHEMA_DIGEST_MAX, SKILL_MD_MAX, UI_SUMMARY_MAX, crlf_len,
};

fn skills_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("templates")
        .join("skills")
}

fn read(relative: &str) -> (String, usize) {
    let path = skills_dir().join(relative);
    let bytes = std::fs::read(&path)
        .unwrap_or_else(|error| panic!("could not read {}: {error}", path.display()));
    let text = String::from_utf8_lossy(&bytes).into_owned();
    let len = crlf_len(&text).max(bytes.len());
    (text, len)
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
            let text = String::from_utf8_lossy(&bytes);
            Some((
                path.file_name()
                    .and_then(|name| name.to_str())
                    .expect("utf-8 filename")
                    .to_owned(),
                crlf_len(&text).max(bytes.len()),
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
    assert!(
        REFERENCES_TOTAL_MAX - total >= MIN_REFERENCES_CRLF_HEADROOM,
        "references CRLF headroom {} B < {MIN_REFERENCES_CRLF_HEADROOM} B",
        REFERENCES_TOTAL_MAX - total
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
    let diff = mp_runtime::state_diff::diff_values(
        &left,
        &right,
        mp_runtime::state_diff::DEFAULT_DIFF_LIMIT,
    );
    assert_eq!(diff.total, 65);
    assert!(diff.truncated);
    assert_eq!(diff.first.len(), mp_runtime::state_diff::DEFAULT_DIFF_LIMIT);
    let bytes = serde_json::to_string(&diff.to_json("a.json", "b.json"))
        .unwrap()
        .len();
    assert!(bytes <= 2_048, "diff envelope is {bytes} B");
}

#[test]
fn stdout_json_cap_matches_the_documented_budget() {
    let mp = env!("CARGO_BIN_EXE_mp");
    let cap = mp_runtime::json_budget::STDOUT_JSON_CAP_BYTES;
    assert!(SCHEMA_DIGEST_MAX < cap, "digest must fit the stdout cap");
    for args in [
        &["capabilities", "--json"][..],
        &["schema", "digest", "--json"][..],
    ] {
        let out = std::process::Command::new(mp)
            .args(args)
            .output()
            .expect("run mp CLI");
        assert!(
            out.status.success(),
            "{args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            out.stdout.len() <= cap,
            "{args:?} stdout {} B exceeds cap {cap} B",
            out.stdout.len()
        );
    }
}

#[test]
fn ui_summary_for_a_busy_screen_stays_small() {
    let children: Vec<serde_json::Value> = (0..50)
        .map(|i| {
            serde_json::json!({
                "type": "button",
                "name": format!("btn_{i}"),
                "label": format!("Button {i} overflow check"),
                "width": 180.0,
                "height": 44.0
            })
        })
        .collect();
    let doc: mp_schema::UiDoc = serde_json::from_value(serde_json::json!({
        "root": {
            "type": "stack",
            "direction": "column",
            "children": children
        }
    }))
    .unwrap();
    let mut tree = mp_runtime::ui::UiTree::from_doc(&doc);
    tree.update([360.0, 640.0], mp_platform::SafeAreaInsets::default());
    let diag = mp_runtime::ui::ui_diagnostics_for(
        &tree,
        &mp_runtime::ui::UiTheme::default(),
        None,
        [360.0, 640.0],
    );
    let summary = diag.summary();
    let bytes = serde_json::to_string(&summary).unwrap().len();
    assert!(bytes <= UI_SUMMARY_MAX, "UI summary is {bytes} B");
    assert_eq!(summary.widget_count, 50);
    assert!(summary.problems.len() <= 8);
}
