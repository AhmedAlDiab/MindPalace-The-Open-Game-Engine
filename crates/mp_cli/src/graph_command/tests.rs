//! Unit tests for `mp graph`.

use std::path::Path;

use super::artifact::build_graph;
use super::data_extract::extract_file;
use super::scan::scan_project;

fn fixture(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
}

#[test]
fn builds_deterministic_graph_for_fixture() {
    let proj = scan_project(&fixture("graph-project")).expect("scan graph-project");
    let missing_cache = std::env::temp_dir().join("mp-nonexistent-graph-cache.json");
    let a = build_graph(&proj, &missing_cache).expect("build a");
    let b = build_graph(&proj, &missing_cache).expect("build b");
    assert_eq!(a.artifact.digest, b.artifact.digest);
    assert!(a.artifact.digest.starts_with("sha256:"));
    assert!(a.artifact.complete);
    assert!(
        a.artifact
            .nodes
            .iter()
            .any(|n| n.id == "crate:graph_fixture")
    );
    assert!(
        a.artifact
            .nodes
            .iter()
            .any(|n| n.id == "scene:scenes/main.scene.json")
    );
}

#[test]
fn broken_scene_degrades_with_diagnostic() {
    let proj = scan_project(&fixture("graph-broken")).expect("scan graph-broken");
    let scene = proj
        .files
        .iter()
        .find(|f| f.rel_path == "scenes/broken.scene.json")
        .expect("broken scene scanned");
    let ext = extract_file(scene, false);
    assert!(
        ext.nodes
            .iter()
            .any(|n| n.id == "scene:scenes/broken.scene.json")
    );
    assert!(
        ext.diagnostics
            .iter()
            .any(|d| d.code == "GRAPH_PARSE_FAILED")
    );
}

#[test]
fn luau_extract_handles_fixtures_scaffold_and_broken() {
    use super::data_extract::FileExtract;
    use super::luau_extract::extract_luau_text;

    for rel in ["scripts/main.luau", "scripts/lib/clock.luau"] {
        let path = fixture("graph-project").join(rel);
        let text = std::fs::read_to_string(&path).expect("read fixture luau");
        let mut out = FileExtract::default();
        assert!(
            extract_luau_text(rel, &text, &mut out),
            "{rel}: {:?}",
            out.diagnostics
        );
        assert!(
            out.nodes.iter().any(|n| n.kind == "function"),
            "{rel} missing fn"
        );
    }

    let mut starter_out = FileExtract::default();
    assert!(
        extract_luau_text(
            "scripts/main.luau",
            crate::scaffold_luau::STARTER_LUAU,
            &mut starter_out
        ),
        "scaffold starter: {:?}",
        starter_out.diagnostics
    );
    assert!(starter_out.nodes.len() >= 3);

    let broken_path = fixture("graph-broken").join("scripts/broken.luau");
    let broken_text = std::fs::read_to_string(&broken_path).expect("read broken.luau");
    let mut broken_out = FileExtract::default();
    assert!(!extract_luau_text(
        "scripts/broken.luau",
        &broken_text,
        &mut broken_out
    ));
    assert!(
        broken_out
            .diagnostics
            .iter()
            .any(|d| d.code == "GRAPH_PARSE_FAILED")
    );
}
