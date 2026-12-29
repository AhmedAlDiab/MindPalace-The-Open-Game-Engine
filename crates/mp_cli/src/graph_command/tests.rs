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
    let ext = extract_file(scene);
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
