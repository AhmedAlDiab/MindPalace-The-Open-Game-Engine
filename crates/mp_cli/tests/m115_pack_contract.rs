//! Frontmatter, normalized pack identity and real UI summary budgets.
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{fs, path::Path, process::Command};

#[path = "pack_budget/mod.rs"]
mod pack_budget;

static DIRS: AtomicUsize = AtomicUsize::new(0);

fn diff(path: &Path) -> serde_json::Value {
    let output = Command::new(env!("CARGO_BIN_EXE_mp"))
        .current_dir(path)
        .args(["doctor", "--api-diff", "--json"])
        .output()
        .unwrap();
    serde_json::from_slice(&output.stdout).unwrap()
}

#[test]
fn yaml_v21_and_legacy_headers_survive_normalized_checkouts() {
    let root = std::env::temp_dir().join(format!(
        "mp-m115-pack-{}-{}",
        std::process::id(),
        DIRS.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = fs::remove_dir_all(&root);
    let output = Command::new(env!("CARGO_BIN_EXE_mp"))
        .args(["new", root.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stdout)
    );
    let pack = root.join(".agents/skills/mindpalace");
    let skill = pack.join("SKILL.md");
    let original = fs::read_to_string(&skill).unwrap().replace("\r\n", "\n");
    assert!(original.starts_with("---\nname: mindpalace\ndescription: "));
    assert!(original.contains("\n---\n<!-- mp_skill_pack: 33 pack_version: 33"));
    let route = original.lines().find(|s| s.contains("rust-api.md"));
    assert!(route.is_some_and(|s| s.contains("Luau")));
    assert!(original.replace('\n', "\r\n").len() <= pack_budget::SKILL_MD_MAX);
    let mut files = vec![root.join("AGENTS.md"), skill.clone()];
    files.extend(
        fs::read_dir(pack.join("references"))
            .unwrap()
            .map(|e| e.unwrap().path()),
    );
    for path in &files {
        let text = fs::read_to_string(path).unwrap().replace("\r\n", "\n");
        fs::write(path, text).unwrap();
    }
    let lf = diff(&root);
    assert_eq!(lf["skill_pack_version"], 33);
    assert_eq!(lf["project"]["version"], 33);
    assert_eq!(lf["project"]["digest"], "e358374612ad2af9");
    assert_eq!(lf["project"]["status"], "current");
    assert!(original.contains(lf["project"]["digest"].as_str().unwrap()));
    let mut references_crlf = 0;
    let mut pack_crlf = 0;
    for path in &files {
        let text = fs::read_to_string(path).unwrap().replace('\n', "\r\n");
        pack_crlf += text.len();
        if path.parent() == Some(pack.join("references").as_path()) {
            references_crlf += text.len();
        }
        fs::write(path, text).unwrap();
    }
    assert!(
        references_crlf < pack_budget::REFERENCES_TOTAL_MAX,
        "{references_crlf} reference bytes"
    );
    let reserve = pack_budget::REFERENCES_TOTAL_MAX - references_crlf;
    assert!(reserve >= pack_budget::MIN_REFERENCES_CRLF_HEADROOM);
    assert!(
        pack_crlf < pack_budget::PACK_TOTAL_MAX,
        "{pack_crlf} pack bytes"
    );
    let crlf = diff(&root);
    assert_eq!(crlf["project"]["digest"], lf["project"]["digest"]);
    assert_eq!(crlf["project"]["status"], "current");
    fs::write(
        &skill,
        "<!-- mp_skill_pack: 16 api_digest: 89ceb73cdc6b4682 -->\n",
    )
    .unwrap();
    let legacy = diff(&root);
    assert_eq!(legacy["project"]["version"], 16);
    assert_eq!(legacy["project"]["status"], "different");
    fs::write(
        &skill,
        "<!-- mp_skill_pack: 17 api_digest: 4d56ed4c5038d562 -->\n",
    )
    .unwrap();
    let previous = diff(&root);
    assert_eq!(previous["project"]["version"], 17);
    assert_eq!(previous["project"]["status"], "different");
    fs::write(
        &skill,
        "<!-- mp_skill_pack: 18 api_digest: 3349acefc2f3f689 -->\n",
    )
    .unwrap();
    let previous = diff(&root);
    assert_eq!(previous["project"]["version"], 18);
    assert_eq!(previous["project"]["status"], "different");
    fs::write(
        &skill,
        "<!-- mp_skill_pack: 19 api_digest: 2929876d354a8082 -->\n",
    )
    .unwrap();
    let previous = diff(&root);
    assert_eq!(previous["project"]["version"], 19);
    assert_eq!(previous["project"]["status"], "different");
    fs::write(
        &skill,
        "<!-- mp_skill_pack: 20 api_digest: 8ed991603807e071 -->\n",
    )
    .unwrap();
    let previous = diff(&root);
    assert_eq!(previous["project"]["version"], 20);
    assert_eq!(previous["project"]["status"], "different");
    fs::write(
        &skill,
        "<!-- mp_skill_pack: 31 pack_version: 31 api_digest: 35c62196fe5d401f -->\n",
    )
    .unwrap();
    let previous = diff(&root);
    assert_eq!(previous["project"]["version"], 31);
    assert_eq!(previous["project"]["status"], "different");
    fs::write(
        &skill,
        "<!-- mp_skill_pack: 32 pack_version: 32 api_digest: 2c5b4205d6194c68 -->\n",
    )
    .unwrap();
    let previous = diff(&root);
    assert_eq!(previous["project"]["version"], 32);
    assert_eq!(previous["project"]["status"], "different");
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn serialized_ui_summary_includes_motion_counters_within_budget() {
    use mp_runtime::ui::diagnostics::{UiDiagnostics, UiWidgetDiag};
    let diagnostics = UiDiagnostics {
        dropped_colliders: u32::MAX,
        dropped_tweens: u32::MAX,
        dropped_timelines: u32::MAX,
        dropped_anim_events: u32::MAX,
        widgets: (0..50)
            .map(|widget| UiWidgetDiag {
                widget,
                name: None,
                kind: "button",
                rect: [4., f32::from(widget) * 12., 180., 44.],
                truncated: false,
                overflowed: true,
                out_of_bounds: false,
                disabled: false,
                open: None,
            })
            .collect(),
        warnings: (0..4)
            .map(|i| format!("widget btn_{i} (button) label overflowed"))
            .collect(),
        ..UiDiagnostics::default()
    };
    let summary = diagnostics.summary();
    let bytes = serde_json::to_vec(&summary).unwrap();
    assert!(
        bytes.len() <= pack_budget::UI_SUMMARY_MAX,
        "{} bytes",
        bytes.len()
    );
    let value: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(value["widget_count"], 50);
    assert_eq!(value["problems"].as_array().unwrap().len(), 8);
    assert_eq!(value["dropped_tweens"], u32::MAX);
    assert_eq!(value["dropped_colliders"], u32::MAX);
    assert_eq!(value["dropped_timelines"], u32::MAX);
    assert_eq!(value["dropped_anim_events"], u32::MAX);
    let zero = serde_json::to_value(UiDiagnostics::default().summary()).unwrap();
    assert!(zero.get("dropped_tweens").is_none());
    assert!(zero.get("dropped_timelines").is_none());
    assert!(zero.get("dropped_anim_events").is_none());
}
