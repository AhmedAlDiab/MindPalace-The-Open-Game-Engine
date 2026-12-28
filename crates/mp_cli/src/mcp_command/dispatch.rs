//! Tool dispatch adapter mapping MCP `tools/call` requests to `mp` CLI invocations.

use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};

pub(super) fn call_tool(exe: &Path, root: &str, name: &str, args: &Value) -> (u8, String) {
    let target = args.get("path").and_then(Value::as_str).unwrap_or(root);
    let cli_args = match name {
        "mp_budget" => {
            let mut a = vec!["budget".to_owned(), target.to_owned(), "--json".to_owned()];
            if let Some(p) = args.get("preset").and_then(Value::as_str) {
                a.extend(["--preset".to_owned(), p.to_owned()]);
            }
            if let Some(m) = args.get("max_bytes").and_then(Value::as_u64) {
                a.extend(["--max-bytes".to_owned(), m.to_string()]);
            }
            a
        }
        "mp_diff" => {
            let a_img = args.get("a").and_then(Value::as_str).unwrap_or("");
            let b_img = args.get("b").and_then(Value::as_str).unwrap_or("");
            let mut a = vec![
                "diff".to_owned(),
                a_img.to_owned(),
                b_img.to_owned(),
                "--json".to_owned(),
            ];
            if let Some(o) = args.get("out").and_then(Value::as_str) {
                a.extend(["--out".to_owned(), o.to_owned()]);
            }
            if let Some(t) = args.get("threshold").and_then(Value::as_u64) {
                a.extend(["--threshold".to_owned(), t.to_string()]);
            }
            if let Some(p) = args.get("max_diff_pct").and_then(Value::as_f64) {
                a.extend(["--max-diff-pct".to_owned(), p.to_string()]);
            }
            a
        }
        "mp_validate" => vec![
            "validate".to_owned(),
            target.to_owned(),
            "--json".to_owned(),
        ],
        "mp_check" => {
            let mut a = vec!["check".to_owned(), target.to_owned(), "--json".to_owned()];
            if let Some(t) = args.get("ticks").and_then(Value::as_u64) {
                a.extend(["--ticks".to_owned(), t.to_string()]);
            }
            if args.get("skip_snap").and_then(Value::as_bool) == Some(true) {
                a.push("--skip-snap".to_owned());
            }
            a
        }
        "mp_sim" => {
            let mut a = vec!["sim".to_owned(), target.to_owned(), "--json".to_owned()];
            if let Some(t) = args.get("ticks").and_then(Value::as_u64) {
                a.extend(["--ticks".to_owned(), t.to_string()]);
            }
            if let Some(s) = args.get("seed").and_then(Value::as_u64) {
                a.extend(["--seed".to_owned(), s.to_string()]);
            }
            if let Some(i) = args.get("input").and_then(Value::as_str) {
                a.extend(["--input".to_owned(), i.to_owned()]);
            }
            if let Some(m) = args.get("metrics").and_then(Value::as_str) {
                a.extend(["--metrics".to_owned(), m.to_owned()]);
            }
            a
        }
        "mp_snap" => {
            let scene = args.get("scene").and_then(Value::as_str).unwrap_or(root);
            let mut a = vec![
                "snap".to_owned(),
                "--scene".to_owned(),
                scene.to_owned(),
                "--json".to_owned(),
            ];
            if let Some(t) = args.get("tick").and_then(Value::as_u64) {
                a.extend(["--tick".to_owned(), t.to_string()]);
            }
            if let Some(o) = args.get("out").and_then(Value::as_str) {
                a.extend(["--out".to_owned(), o.to_owned()]);
            }
            if args.get("matrix").and_then(Value::as_bool) == Some(true) {
                a.push("--matrix".to_owned());
            }
            if let Some(q) = args.get("query").and_then(Value::as_str) {
                a.extend(["--query".to_owned(), q.to_owned()]);
            }
            if args.get("ascii").and_then(Value::as_bool) == Some(true) {
                a.push("--ascii".to_owned());
            }
            if args.get("dom").and_then(Value::as_bool) == Some(true) {
                a.push("--dom".to_owned());
            }
            a
        }
        "mp_explain" => {
            let code = args.get("code").and_then(Value::as_str).unwrap_or("");
            vec!["explain".to_owned(), code.to_owned(), "--json".to_owned()]
        }
        "mp_rewind" => {
            let mut a = vec!["rewind".to_owned(), target.to_owned(), "--json".to_owned()];
            if let Some(t) = args.get("at").and_then(Value::as_u64) {
                a.extend(["--at".to_owned(), t.to_string()]);
            }
            if let Some(w) = args.get("window").and_then(Value::as_u64) {
                a.extend(["--window".to_owned(), w.to_string()]);
            }
            if let Some(s) = args.get("step").and_then(Value::as_u64) {
                a.extend(["--step".to_owned(), s.to_string()]);
            }
            if let Some(s) = args.get("seed").and_then(Value::as_u64) {
                a.extend(["--seed".to_owned(), s.to_string()]);
            }
            if let Some(i) = args.get("input").and_then(Value::as_str) {
                a.extend(["--input".to_owned(), i.to_owned()]);
            }
            if let Some(w) = args.get("watch").and_then(Value::as_str) {
                a.extend(["--watch".to_owned(), w.to_owned()]);
            }
            a
        }
        "mp_perceive" => {
            let mut a = vec![
                "perceive".to_owned(),
                target.to_owned(),
                "--json".to_owned(),
            ];
            if let Some(t) = args.get("tick").and_then(Value::as_u64) {
                a.extend(["--tick".to_owned(), t.to_string()]);
            }
            if let Some(s) = args.get("seed").and_then(Value::as_u64) {
                a.extend(["--seed".to_owned(), s.to_string()]);
            }
            if let Some(i) = args.get("input").and_then(Value::as_str) {
                a.extend(["--input".to_owned(), i.to_owned()]);
            }
            a
        }
        "mp_playtest" => {
            let mut a = vec![
                "playtest".to_owned(),
                target.to_owned(),
                "--json".to_owned(),
            ];
            if let Some(i) = args.get("input").and_then(Value::as_str) {
                a.extend(["--input".to_owned(), i.to_owned()]);
            }
            if let Some(t) = args.get("ticks").and_then(Value::as_u64) {
                a.extend(["--ticks".to_owned(), t.to_string()]);
            }
            if let Some(f) = args.get("from").and_then(Value::as_str) {
                a.extend(["--from".to_owned(), f.to_owned()]);
            }
            if let Some(w) = args.get("stuck_window").and_then(Value::as_u64) {
                a.extend(["--stuck-window".to_owned(), w.to_string()]);
            }
            if let Some(o) = args.get("out").and_then(Value::as_str) {
                a.extend(["--out".to_owned(), o.to_owned()]);
            }
            a
        }
        "mp_scene_patch" => {
            let patch = args
                .get("patch")
                .map(|v| v.to_string())
                .unwrap_or_else(|| "[]".to_owned());
            let mut a = vec![
                "scene".to_owned(),
                "patch".to_owned(),
                target.to_owned(),
                patch,
                "--json".to_owned(),
            ];
            if let Some(r) = args.get("expect_rev").and_then(Value::as_str) {
                a.extend(["--expect-rev".to_owned(), r.to_owned()]);
            }
            if args.get("dry_run").and_then(Value::as_bool) == Some(true) {
                a.push("--dry-run".to_owned());
            }
            a
        }
        "mp_schema" => {
            let comp = args
                .get("component")
                .and_then(Value::as_str)
                .unwrap_or("digest");
            let mut a = vec!["schema".to_owned(), comp.to_owned(), "--json".to_owned()];
            if args.get("three_d").and_then(Value::as_bool) == Some(true) {
                a.push("--3d".to_owned());
            }
            a
        }
        other => {
            return (
                1,
                json!({ "ok": false, "exit_code": 1, "error": format!("unknown tool `{other}`") })
                    .to_string(),
            );
        }
    };
    match Command::new(exe).args(&cli_args).output() {
        Ok(out) => {
            let code = match out.status.code() {
                Some(c @ 0..=5) => c as u8,
                _ => 4,
            };
            let text = String::from_utf8_lossy(&out.stdout).trim().to_owned();
            let body = if text.is_empty() {
                json!({ "ok": false, "exit_code": code, "error": String::from_utf8_lossy(&out.stderr).trim() }).to_string()
            } else {
                text
            };
            (code, body)
        }
        Err(e) => (
            4,
            json!({ "ok": false, "exit_code": 4, "error": e.to_string() }).to_string(),
        ),
    }
}
