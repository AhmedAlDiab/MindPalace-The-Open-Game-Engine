//! Integration and contract tests for `mp graph build`, `status`, and `query`.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn copy_fixture(name: &str, crlf: bool) -> PathBuf {
    let n = NEXT_DIR.fetch_add(1, Ordering::Relaxed);
    let dst = std::env::temp_dir().join(format!("mp-graph-test-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dst);
    let src = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    copy_dir_recursive(&src, &dst, crlf);
    dst
}

fn copy_dir_recursive(src: &Path, dst: &Path, crlf: bool) {
    std::fs::create_dir_all(dst).expect("mkdir");
    for entry in std::fs::read_dir(src).expect("read_dir") {
        let entry = entry.expect("entry");
        let (p, target) = (entry.path(), dst.join(entry.file_name()));
        if p.is_dir() {
            copy_dir_recursive(&p, &target, crlf);
            continue;
        }
        let bytes = std::fs::read(&p).expect("read fixture file");
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
        if crlf && matches!(ext, "rs" | "luau" | "json" | "toml") {
            let text = String::from_utf8(bytes)
                .expect("utf8")
                .replace("\r\n", "\n")
                .replace('\n', "\r\n");
            std::fs::write(&target, text).expect("write crlf");
        } else {
            std::fs::write(&target, bytes).expect("write file");
        }
    }
}

fn run_json(args: &[&str]) -> (i32, Value, String, String) {
    let out = Command::new(mp()).args(args).output().expect("run mp");
    let code = out.status.code().unwrap_or(-1);
    let stdout = String::from_utf8(out.stdout).expect("utf8 stdout");
    let stderr = String::from_utf8(out.stderr).expect("utf8 stderr");
    let val: Value = serde_json::from_str(stdout.trim())
        .unwrap_or_else(|e| panic!("invalid JSON ({e}) for {args:?}: {stdout:?}"));
    (code, val, stdout, stderr)
}

fn mp_graph(dir: &Path, sub: &str, extra: &[&str]) -> (i32, Value, String, String) {
    let mut args = vec!["graph", sub, dir.to_str().unwrap()];
    args.extend_from_slice(extra);
    args.push("--json");
    run_json(&args)
}

#[test]
fn graph_build_json_is_compact_sorted_and_normalized() {
    let dir = copy_fixture("graph-project", false);
    let (code, j, stdout, stderr) = mp_graph(&dir, "build", &[]);
    assert_eq!(code, 0, "stderr={stderr} stdout={stdout}");
    assert!(stderr.is_empty(), "stderr={stderr}");
    assert!(
        stdout.len() < 2_048,
        "build JSON {} B >= 2048",
        stdout.len()
    );
    assert_eq!(
        (&j["ok"], &j["command"], &j["graph_schema"], &j["complete"]),
        (
            &Value::Bool(true),
            &serde_json::json!("graph build"),
            &serde_json::json!(1),
            &Value::Bool(true)
        )
    );
    assert!(j["digest"].as_str().unwrap().starts_with("sha256:"));
    assert!(j["omitted"]["nodes"].is_u64() && j["omitted"]["edges"].is_u64());
    assert!(!stdout.contains(&dir.to_string_lossy().into_owned()));

    let ids: Vec<&str> = j["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|n| n["id"].as_str().unwrap())
        .collect();
    let mut sorted = ids.clone();
    sorted.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
    assert_eq!(ids, sorted, "nodes must be sorted by UTF-8 id bytes");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn graph_build_is_byte_identical_and_crlf_invariant() {
    let lf = copy_fixture("graph-project", false);
    let crlf = copy_fixture("graph-project", true);
    let (c1, j1, s1, _) = mp_graph(&lf, "build", &[]);
    let (c2, j2, s2, _) = mp_graph(&lf, "build", &[]);
    assert_eq!(
        (c1, c2, s1 == s2, j1["digest"] == j2["digest"]),
        (0, 0, true, true)
    );
    let (cc, jc, _, _) = mp_graph(&crlf, "build", &[]);
    assert_eq!((cc, j1["digest"] == jc["digest"]), (0, true));

    let cache = lf.join(".mp/graph/cache.json");
    std::fs::write(&cache, b"{corrupt").unwrap();
    assert_eq!(mp_graph(&lf, "build", &[]).1["digest"], j1["digest"]);
    std::fs::remove_file(&cache).unwrap();
    assert_eq!(mp_graph(&lf, "build", &[]).1["digest"], j1["digest"]);
    std::fs::remove_dir_all(lf).unwrap();
    std::fs::remove_dir_all(crlf).unwrap();
}

#[test]
fn graph_status_reports_counts_and_staleness() {
    let dir = copy_fixture("graph-project", false);
    let (cm, jm, sm, _) = mp_graph(&dir, "status", &[]);
    assert_eq!(cm, 0);
    assert!(sm.len() < 1_024, "status missing {} B >= 1024", sm.len());
    assert_eq!(
        (&jm["artifact"], &jm["stale"]),
        (&Value::Null, &Value::Bool(true))
    );

    assert_eq!(mp_graph(&dir, "build", &[]).0, 0);
    let (c0, j0, s0, _) = mp_graph(&dir, "status", &[]);
    assert_eq!(c0, 0);
    assert!(s0.len() < 1_024, "status fresh {} B >= 1024", s0.len());
    assert_eq!(j0["stale"], false);
    assert!(j0["counts"]["nodes"].as_u64().unwrap() > 0);

    let scene = dir.join("scenes/level2.scene.json");
    std::fs::write(
        &scene,
        format!("{}\n", std::fs::read_to_string(&scene).unwrap()),
    )
    .unwrap();
    let (cs, js, _, _) = mp_graph(&dir, "status", &[]);
    assert_eq!((cs, js["stale"].as_bool()), (0, Some(true)));
    assert!(
        js["stale_files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "scenes/level2.scene.json")
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn graph_build_check_exits_3_and_expect_digest_exits_5() {
    let dir = copy_fixture("graph-project", false);
    let digest = mp_graph(&dir, "build", &[]).1["digest"]
        .as_str()
        .unwrap()
        .to_owned();
    let art_path = dir.join(".mp/graph/graph.json");
    let orig = std::fs::read(&art_path).unwrap();

    let (ce, je, _, _) = mp_graph(&dir, "build", &["--expect-digest", "sha256:0000"]);
    assert_eq!(
        (ce, je["error_code"].as_str()),
        (5, Some("GRAPH_DIGEST_MISMATCH"))
    );
    assert_eq!(
        mp_graph(&dir, "build", &["--expect-digest", &digest, "--check"]).0,
        0
    );

    std::fs::write(dir.join("scenes/level2.scene.json"), "{}\n").unwrap();
    let (cd, jd, _, _) = mp_graph(&dir, "build", &["--check"]);
    assert_eq!((cd, jd["error_code"].as_str()), (3, Some("GRAPH_DIVERGED")));
    assert_eq!(std::fs::read(&art_path).unwrap(), orig);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn graph_build_degrades_on_broken_scene_and_strict_exits_1() {
    let dir = copy_fixture("graph-broken", false);
    let (c, j, _, _) = mp_graph(&dir, "build", &[]);
    assert_eq!((c, j["complete"].as_bool()), (0, Some(false)));
    assert!(j["counts"]["diagnostics"].as_u64().unwrap() >= 1);
    let (cs, js, _, _) = mp_graph(&dir, "build", &["--strict"]);
    assert_eq!(
        (cs, js["error_code"].as_str()),
        (1, Some("GRAPH_INCOMPLETE"))
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn graph_query_fails_closed_when_stale_and_allow_stale_answers() {
    let dir = copy_fixture("graph-project", false);
    mp_graph(&dir, "build", &[]);
    std::fs::write(dir.join("extra.txt"), "changed\n").unwrap();

    let (cs, js, _, _) = mp_graph(&dir, "query", &["--op", "find", "--symbol", "hero"]);
    assert_eq!((cs, js["error_code"].as_str()), (1, Some("GRAPH_STALE")));
    assert_eq!(js["hint"], "run mp graph build");

    let (ca, ja, _, _) = mp_graph(
        &dir,
        "query",
        &["--op", "find", "--symbol", "hero", "--allow-stale"],
    );
    assert_eq!((ca, ja["graph"]["stale"].as_bool()), (0, Some(true)));
    assert!(
        ja["stale_files"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == "extra.txt")
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn graph_query_find_callers_callees_blast_and_omitted() {
    let dir = copy_fixture("graph-project", false);
    let digest = mp_graph(&dir, "build", &[]).1["digest"].clone();

    let (cf, jf, _, _) = mp_graph(
        &dir,
        "query",
        &["--op", "find", "--symbol", "scene", "--limit", "1"],
    );
    assert_eq!((cf, jf["matches"].as_array().unwrap().len()), (0, 1));
    assert!(jf["omitted"]["matches"].as_u64().unwrap() >= 1);

    let (cc, jc, _, _) = mp_graph(
        &dir,
        "query",
        &[
            "--op",
            "callers",
            "--symbol",
            "asset:assets/textures/ui.atlas.json",
        ],
    );
    assert_eq!(cc, 0);
    assert!(jc["edges"].as_array().unwrap().iter().any(|e| e["from"] == "entity:scenes/main.scene.json#hero" && e["kind"] == "references"));

    let (cb, jb, _, _) = mp_graph(
        &dir,
        "query",
        &[
            "--op",
            "blast",
            "--symbol",
            "component:Transform",
            "--depth",
            "1",
        ],
    );
    assert_eq!(
        (
            cb,
            jb["direction"].as_str(),
            jb["truncated_by_depth"].as_bool()
        ),
        (0, Some("reverse"), Some(true))
    );
    assert_eq!(jb["graph"]["digest"], digest);

    let (cs, js, _, _) = mp_graph(
        &dir,
        "query",
        &[
            "--op",
            "snippet",
            "--symbol",
            "scene:scenes/level2.scene.json",
            "--max-bytes",
            "64",
        ],
    );
    assert_eq!((cs, js["truncated"].as_bool()), (0, Some(true)));
    assert!(js["omitted_bytes"].as_u64().unwrap() > 0);
    let (ce, je, _, _) = run_json(&["explain", "GRAPH_STALE", "--json"]);
    assert_eq!((ce, je["code"].as_str()), (0, Some("GRAPH_STALE")));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn graph_build_adaptive_cap_stays_under_2kb_with_long_paths() {
    let dir = copy_fixture("graph-project", false);
    let icon_dir = dir.join("android/app/src/main/res/mipmap-xxxhdpi-very-long-resource-dir");
    std::fs::create_dir_all(&icon_dir).unwrap();
    for i in 0..16 {
        let name = format!("ic_launcher_foreground_adaptive_icon_variant_{i:02}.png");
        std::fs::write(icon_dir.join(name), b"\x89PNG").unwrap();
    }
    let (code, j, stdout, stderr) = mp_graph(&dir, "build", &[]);
    assert_eq!(code, 0, "stderr={stderr} stdout={stdout}");
    assert!(
        stdout.len() < 2_048,
        "build JSON with long paths {} B >= 2048",
        stdout.len()
    );
    assert!(
        j["omitted"]["nodes"].as_u64().unwrap() > 0 || j["omitted"]["edges"].as_u64().unwrap() > 0
    );
    std::fs::remove_dir_all(dir).unwrap();
}
