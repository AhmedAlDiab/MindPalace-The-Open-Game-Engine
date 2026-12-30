//! Tool dispatch adapter mapping MCP `tools/call` requests to `mp` CLI invocations.

use std::path::Path;
use std::process::Command;

use serde_json::{Value, json};

use super::guard::{contain_optional_from, contain_path, reject_flag_injection};

fn resolve_target(root: &Path, args: &Value, field: &str) -> Result<String, (u8, Value)> {
    match args.get(field).and_then(Value::as_str) {
        Some(raw) => contain_path(root, raw, field, true),
        None => Ok(root.to_string_lossy().into_owned()),
    }
}

fn safe_flag<'a>(args: &'a Value, field: &str) -> Result<Option<&'a str>, (u8, Value)> {
    match args.get(field).and_then(Value::as_str) {
        Some(val) => {
            reject_flag_injection(field, val)?;
            Ok(Some(val))
        }
        None => Ok(None),
    }
}

fn build_cli_args(canon_root: &Path, name: &str, args: &Value) -> Result<Vec<String>, (u8, Value)> {
    let target = resolve_target(canon_root, args, "path")?;
    let opt_input = |a: &mut Vec<String>| -> Result<(), (u8, Value)> {
        if let Some(i) = args.get("input").and_then(Value::as_str) {
            a.extend([
                "--input".to_owned(),
                contain_path(canon_root, i, "input", false)?,
            ]);
        }
        Ok(())
    };
    let cli_args = match name {
        "mp_budget" => {
            let mut a = vec!["budget".to_owned(), target, "--json".to_owned()];
            if let Some(p) = safe_flag(args, "preset")? {
                a.extend(["--preset".to_owned(), p.to_owned()]);
            }
            if let Some(m) = args.get("max_bytes").and_then(Value::as_u64) {
                a.extend(["--max-bytes".to_owned(), m.to_string()]);
            }
            a
        }
        "mp_diff" => {
            let a_img = contain_path(
                canon_root,
                args.get("a").and_then(Value::as_str).unwrap_or(""),
                "a",
                false,
            )?;
            let b_img = contain_path(
                canon_root,
                args.get("b").and_then(Value::as_str).unwrap_or(""),
                "b",
                false,
            )?;
            let mut a = vec!["diff".to_owned(), a_img, b_img, "--json".to_owned()];
            if let Some(o) = args.get("out").and_then(Value::as_str) {
                a.extend([
                    "--out".to_owned(),
                    contain_path(canon_root, o, "out", false)?,
                ]);
            }
            if let Some(t) = args.get("threshold").and_then(Value::as_u64) {
                a.extend(["--threshold".to_owned(), t.to_string()]);
            }
            if let Some(p) = args.get("max_diff_pct").and_then(Value::as_f64) {
                a.extend(["--max-diff-pct".to_owned(), p.to_string()]);
            }
            a
        }
        "mp_validate" => vec!["validate".to_owned(), target, "--json".to_owned()],
        "mp_check" => {
            let mut a = vec!["check".to_owned(), target, "--json".to_owned()];
            if let Some(t) = args.get("ticks").and_then(Value::as_u64) {
                a.extend(["--ticks".to_owned(), t.to_string()]);
            }
            if args.get("skip_snap").and_then(Value::as_bool) == Some(true) {
                a.push("--skip-snap".to_owned());
            }
            a
        }
        "mp_sim" => {
            let mut a = vec!["sim".to_owned(), target, "--json".to_owned()];
            if let Some(t) = args.get("ticks").and_then(Value::as_u64) {
                a.extend(["--ticks".to_owned(), t.to_string()]);
            }
            if let Some(s) = args.get("seed").and_then(Value::as_u64) {
                a.extend(["--seed".to_owned(), s.to_string()]);
            }
            opt_input(&mut a)?;
            if let Some(m) = safe_flag(args, "metrics")? {
                a.extend(["--metrics".to_owned(), m.to_owned()]);
            }
            a
        }
        "mp_snap" => {
            let scene = resolve_target(canon_root, args, "scene")?;
            let mut a = vec![
                "snap".to_owned(),
                "--scene".to_owned(),
                scene,
                "--json".to_owned(),
            ];
            if let Some(t) = args.get("tick").and_then(Value::as_u64) {
                a.extend(["--tick".to_owned(), t.to_string()]);
            }
            if let Some(o) = args.get("out").and_then(Value::as_str) {
                a.extend([
                    "--out".to_owned(),
                    contain_path(canon_root, o, "out", false)?,
                ]);
            }
            if args.get("matrix").and_then(Value::as_bool) == Some(true) {
                a.push("--matrix".to_owned());
            }
            if let Some(q) = safe_flag(args, "query")? {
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
            reject_flag_injection("code", code)?;
            vec!["explain".to_owned(), code.to_owned(), "--json".to_owned()]
        }
        "mp_graph" => {
            let op = args.get("op").and_then(Value::as_str).unwrap_or("");
            reject_flag_injection("op", op)?;
            let mut a = vec![
                "graph".to_owned(),
                "query".to_owned(),
                target,
                "--op".to_owned(),
                op.to_owned(),
                "--json".to_owned(),
            ];
            for (field, flag) in [
                ("symbol", "--symbol"),
                ("kind", "--kind"),
                ("direction", "--direction"),
                ("scope", "--scope"),
            ] {
                if let Some(val) = safe_flag(args, field)? {
                    a.extend([flag.to_owned(), val.to_owned()]);
                }
            }
            for (field, flag) in [
                ("depth", "--depth"),
                ("limit", "--limit"),
                ("max_bytes", "--max-bytes"),
            ] {
                if let Some(n) = args.get(field).and_then(Value::as_u64) {
                    a.extend([flag.to_owned(), n.to_string()]);
                }
            }
            for (field, flag) in [
                ("exclude_tests", "--exclude-tests"),
                ("allow_stale", "--allow-stale"),
            ] {
                if args.get(field).and_then(Value::as_bool) == Some(true) {
                    a.push(flag.to_owned());
                }
            }
            a
        }
        "mp_rewind" => {
            let mut a = vec!["rewind".to_owned(), target, "--json".to_owned()];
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
            opt_input(&mut a)?;
            if let Some(w) = safe_flag(args, "watch")? {
                a.extend(["--watch".to_owned(), w.to_owned()]);
            }
            a
        }
        "mp_perceive" => {
            let mut a = vec!["perceive".to_owned(), target, "--json".to_owned()];
            if let Some(t) = args.get("tick").and_then(Value::as_u64) {
                a.extend(["--tick".to_owned(), t.to_string()]);
            }
            if let Some(s) = args.get("seed").and_then(Value::as_u64) {
                a.extend(["--seed".to_owned(), s.to_string()]);
            }
            opt_input(&mut a)?;
            a
        }
        "mp_playtest" => {
            let mut a = vec!["playtest".to_owned(), target, "--json".to_owned()];
            opt_input(&mut a)?;
            if let Some(t) = args.get("ticks").and_then(Value::as_u64) {
                a.extend(["--ticks".to_owned(), t.to_string()]);
            }
            if let Some(f) = args.get("from").and_then(Value::as_str) {
                a.extend(["--from".to_owned(), contain_optional_from(canon_root, f)?]);
            }
            if let Some(w) = args.get("stuck_window").and_then(Value::as_u64) {
                a.extend(["--stuck-window".to_owned(), w.to_string()]);
            }
            if let Some(o) = args.get("out").and_then(Value::as_str) {
                a.extend([
                    "--out".to_owned(),
                    contain_path(canon_root, o, "out", false)?,
                ]);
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
                target,
                patch,
                "--json".to_owned(),
            ];
            if let Some(r) = safe_flag(args, "expect_rev")? {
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
            reject_flag_injection("component", comp)?;
            let mut a = vec!["schema".to_owned(), comp.to_owned(), "--json".to_owned()];
            if args.get("three_d").and_then(Value::as_bool) == Some(true) {
                a.push("--3d".to_owned());
            }
            a
        }
        other => {
            return Err((
                1,
                json!({ "ok": false, "exit_code": 1, "error": format!("unknown tool `{other}`") }),
            ));
        }
    };
    Ok(cli_args)
}

pub(super) fn call_tool(exe: &Path, canon_root: &Path, name: &str, args: &Value) -> (u8, String) {
    let cli_args = match build_cli_args(canon_root, name, args) {
        Ok(a) => a,
        Err((code, val)) => return (code, val.to_string()),
    };
    match Command::new(exe)
        .current_dir(canon_root)
        .args(&cli_args)
        .output()
    {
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
