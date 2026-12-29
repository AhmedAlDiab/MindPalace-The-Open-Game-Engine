//! End-to-end tests for Rust/Luau code-graph extraction, warm caching, and `mp_graph` MCP.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::{Value, json};

static NEXT_ID: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn temp_dir(tag: &str) -> PathBuf {
    let n = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mp-gcode-{tag}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("mkdir");
    dir
}

fn copy_fixture(name: &str) -> PathBuf {
    let dst = temp_dir(name);
    let src = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name);
    copy_dir(&src, &dst);
    dst
}

fn copy_dir(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).expect("mkdir");
    for entry in std::fs::read_dir(src).expect("read_dir") {
        let p = entry.expect("entry").path();
        let t = dst.join(p.file_name().unwrap());
        if p.is_dir() {
            copy_dir(&p, &t);
        } else {
            std::fs::copy(&p, &t).expect("copy");
        }
    }
}

fn run_json(args: &[&str]) -> (i32, Value, String, String) {
    let out = Command::new(mp()).args(args).output().expect("run mp");
    let (stdout, stderr) = (
        String::from_utf8(out.stdout).unwrap(),
        String::from_utf8(out.stderr).unwrap(),
    );
    let val: Value = serde_json::from_str(stdout.trim())
        .unwrap_or_else(|e| panic!("bad JSON ({e}) {args:?}: {stdout:?}"));
    (out.status.code().unwrap_or(-1), val, stdout, stderr)
}

fn q(p: &str, op: &str, sym: &str) -> (i32, Value) {
    let (c, j, _, _) = run_json(&["graph", "query", p, "--op", op, "--symbol", sym, "--json"]);
    (c, j)
}
fn load_art(dir: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(dir.join(".mp/graph/graph.json")).unwrap()).unwrap()
}
fn has_edge(edges: &[Value], kind: &str, from: &str, to: &str) -> bool {
    edges
        .iter()
        .any(|e| e["kind"] == kind && e["from"] == from && e["to"] == to)
}

#[test]
fn rust_and_luau_extraction_edges_and_snippets() {
    let dir = copy_fixture("graph-project");
    let p = dir.to_str().unwrap();
    assert_eq!(run_json(&["graph", "build", p, "--json"]).0, 0);
    let art = load_art(&dir);
    let edges = art["edges"].as_array().unwrap();

    let (cc, jc) = q(p, "callers", "step_game");
    assert_eq!(cc, 0);
    assert!(
        jc["edges"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "registers_system"
                && e["from"] == "fn:src/lib.rs#GamePlugin::build")
    );
    let (ac, ja) = q(p, "callers", "add_fixed_system");
    assert_eq!(ac, 0);
    assert!(
        ja["edges"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "calls" && e["from"] == "fn:src/lib.rs#GamePlugin::build")
    );

    let (cs, js) = q(p, "snippet", "fn:src/lib.rs#GamePlugin::build");
    let rust_snip = js["text"].as_str().unwrap();
    assert_eq!(cs, 0);
    assert!(rust_snip.contains("add_fixed_system(step_game);") && rust_snip.ends_with('}'));

    let (lc, jl) = q(p, "callers", "clock.tick");
    assert_eq!(lc, 0);
    assert!(
        jl["edges"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["from"] == "fn:scripts/main.luau#M.on_tick"
                && e["site"]["line"].is_u64()
                && e["site"]["col"].is_u64())
    );
    assert!(has_edge(
        edges,
        "imports",
        "file:scripts/main.luau",
        "file:scripts/lib/clock.luau"
    ));
    assert!(has_edge(
        edges,
        "instantiates",
        "fn:scripts/main.luau#M.on_tick",
        "scene:scenes/level2.scene.json"
    ));

    let (ls, ljs) = q(p, "snippet", "fn:scripts/lib/clock.luau#clock.tick");
    let luau_snip = ljs["text"].as_str().unwrap();
    assert_eq!(ls, 0);
    assert!(luau_snip.starts_with("function clock.tick") && luau_snip.ends_with("end"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ambiguous_and_cross_language_and_broken_code() {
    let dir = copy_fixture("graph-project");
    std::fs::write(
        dir.join("src/extra.rs"),
        "pub struct ExtGame;\nimpl ExternalTrait for ExtGame {}\npub fn dup() {}\nfn ref_hero() { let _ = find(\"hero\"); }\n",
    )
    .unwrap();
    std::fs::write(dir.join("src/extra2.rs"), "pub fn dup() {}\n").unwrap();
    std::fs::write(dir.join("src/caller.rs"), "fn call_dup() { dup(); }\n").unwrap();
    std::fs::write(
        dir.join("scripts/refs.luau"),
        "--!strict\nlocal R = {}\nfunction R.go()\n    mp.find(\"hero\")\n    mp.spawn(\"coin\")\nend\nreturn R\n",
    )
    .unwrap();
    assert_eq!(
        run_json(&["graph", "build", dir.to_str().unwrap(), "--json"]).0,
        0
    );
    let art = load_art(&dir);
    let edges = art["edges"].as_array().unwrap();

    assert!(edges.iter().any(|e| e["kind"] == "extends"
        && e["target"] == "ExternalTrait"
        && e["external"] == true));
    let dup = edges
        .iter()
        .find(|e| e["kind"] == "calls" && e["target"] == "dup")
        .unwrap();
    assert_eq!(
        (&dup["to"], dup["confidence"].as_str()),
        (&Value::Null, Some("unknown"))
    );
    assert!(dup["candidates"].as_array().unwrap().len() >= 2);
    assert!(has_edge(
        edges,
        "references",
        "fn:src/extra.rs#ref_hero",
        "entity:scenes/main.scene.json#hero"
    ));
    assert!(has_edge(
        edges,
        "references",
        "fn:scripts/refs.luau#R.go",
        "entity:scenes/main.scene.json#hero"
    ));
    assert!(has_edge(
        edges,
        "instantiates",
        "fn:scripts/refs.luau#R.go",
        "prefab:scenes/main.scene.json#coin"
    ));

    let broken = copy_fixture("graph-broken");
    let (bc, bj, _, _) = run_json(&["graph", "build", broken.to_str().unwrap(), "--json"]);
    assert_eq!((bc, bj["complete"].as_bool()), (0, Some(false)));
    let bart = load_art(&broken);
    let rs = bart["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == "file:src/lib.rs")
        .unwrap();
    assert_eq!(rs["meta"]["parsed"], false);
    let diags = bart["diagnostics"].as_array().unwrap();
    assert!(
        diags
            .iter()
            .any(|d| d["file"] == "src/lib.rs" && d["code"] == "GRAPH_PARSE_FAILED")
    );
    assert!(
        diags
            .iter()
            .any(|d| d["file"] == "scripts/broken.luau" && d["code"] == "GRAPH_PARSE_FAILED")
    );
    assert!(
        bart["edges"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["site"]["file"] == "scripts/broken.luau" && e["kind"] != "contains")
            .all(|e| e["origin"] == "lexer" && e["confidence"] != "verified")
    );
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&broken);
}

#[test]
fn warm_cache_skips_rust_reparse_on_scene_edit() {
    let dir = copy_fixture("graph-project");
    let p = dir.to_str().unwrap();
    let (c1, j1, _, err1) = run_json(&["graph", "build", p, "--timings", "--json"]);
    assert_eq!(c1, 0);
    assert!(err1.contains("rust_parsed=1"), "cold err={err1}");
    let scene = dir.join("scenes/main.scene.json");
    std::fs::write(
        &scene,
        std::fs::read_to_string(&scene)
            .unwrap()
            .replace("\"Hi\"", "\"Hello\""),
    )
    .unwrap();
    let (c2, j2, _, err2) = run_json(&["graph", "build", p, "--timings", "--json"]);
    assert_eq!(c2, 0);
    assert!(err2.contains("rust_parsed=0"), "warm err={err2}");
    assert_ne!(j1["digest"], j2["digest"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mcp_graph_works_read_only_and_rejects_escape() {
    let dir = copy_fixture("graph-project");
    let canon = dir.canonicalize().unwrap();
    let p = canon.to_str().unwrap();
    assert_eq!(run_json(&["graph", "build", p, "--json"]).0, 0);
    let reqs = [
        json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"mp_graph","arguments":{"op":"callers","symbol":"step_game"}}}),
        json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"mp_graph","arguments":{"op":"snippet","symbol":"fn:src/lib.rs#GamePlugin::build"}}}),
        json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"mp_graph","arguments":{"op":"find","path":"../escape"}}}),
    ]
    .iter()
    .map(ToString::to_string)
    .collect::<Vec<_>>()
    .join("\n")
        + "\n";
    let mut child = Command::new(mp())
        .args(["mcp", p, "--read-only"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .as_mut()
        .unwrap()
        .write_all(reqs.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert_eq!(out.status.code(), Some(0));
    let lines: Vec<Value> = String::from_utf8(out.stdout)
        .unwrap()
        .replace("\r\n", "\n")
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0]["result"]["isError"], false);
    assert_eq!(lines[1]["result"]["isError"], false);
    assert_eq!(lines[2]["result"]["isError"], true);
    let esc: Value =
        serde_json::from_str(lines[2]["result"]["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(esc["error_code"], "PATH_ESCAPE");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fresh_empty_scaffold_graph_build_under_2kb() {
    let base = temp_dir("empty-scaffold");
    let proj = base.join("empty_game");
    let p = proj.to_str().unwrap();
    assert_eq!(run_json(&["new", p, "--template", "empty", "--json"]).0, 0);
    let (gc, _, gstdout, gerr) = run_json(&["graph", "build", p, "--json"]);
    assert_eq!(gc, 0, "graph build stderr={gerr}");
    assert!(gstdout.len() < 2_048, "empty {} B >= 2048", gstdout.len());
    let _ = std::fs::remove_dir_all(&base);
}
