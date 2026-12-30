//! Script stage tests that do not need an installed analyzer.

mod strict;

use std::collections::BTreeMap;
use std::fs;

use mp_script::MP_API_DECLARATION;
use serde_json::Value;

use super::staging::Stage;
use super::{diagnostics, imports, lex, run_script_stage};

fn check(files: &[(&str, &str)], verbose: bool) -> Value {
    let project = Stage::create().unwrap();
    for (name, source) in files {
        let path = project.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, source).unwrap();
    }
    let (ok, stage) = run_script_stage(&project.0, verbose);
    assert_eq!(stage["name"], "script");
    assert_eq!(stage["ok"], ok);
    assert_eq!(stage["files_checked"], files.len());
    for (name, source) in files {
        assert_eq!(fs::read(project.0.join(name)).unwrap(), source.as_bytes());
    }
    assert!(!stage.to_string().contains("mp-luau-"), "{stage}");
    stage
}

#[test]
fn private_copy_splits_after_comments_and_maps_original_lines() {
    let stage = Stage::create().unwrap();
    let dir = stage.0.clone();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&dir).unwrap().permissions().mode() & 0o077, 0);
    }
    let prefix = "\r\n --!strict\r\n--!nolint LocalUnused\r\n--[=[\r\n--!nocheck\r\n]=] ";
    let source = format!("{prefix}local n = mp.tick()\r\nreturn n\r\n");
    let first = lex::trivia(&source, 0).unwrap();
    assert_eq!(first, prefix.len());
    let file = "scripts/sub/a.luau";
    let map = stage.write(file, &source, first).unwrap();
    let copy = fs::read_to_string(dir.join(file)).unwrap();
    let declaration = MP_API_DECLARATION.trim_end();
    assert_eq!(
        copy,
        format!("{prefix}\n{declaration}\n{}", &source[first..])
    );
    let last = 6 + declaration.lines().count() as u32;
    assert_eq!(map.original(5), Some(5));
    assert_eq!(map.original(7), None);
    assert_eq!(map.original(last), None);
    assert_eq!(map.original(last + 1), Some(6));
    assert_eq!(map.original(last + 2), Some(7));
    assert!(stage.write(file, &source, first).is_err());
    drop(stage);
    assert!(!dir.exists());
}

#[test]
fn analyzer_columns_restore_only_removed_first_line_trivia() {
    let file = "scripts/indented.luau";
    for prefix in ["--!strict\n    ", "--!strict\r\n--[[comment\r\nends]]    "] {
        let stage = Stage::create().unwrap();
        let source = format!("{prefix}local first_value = 1\n  return first_value\n");
        let first = lex::trivia(&source, 0).unwrap();
        let map = stage.write(file, &source, first).unwrap();
        let maps = BTreeMap::from([(file, map)]);
        let copy = fs::read_to_string(stage.0.join(file)).unwrap();
        let (index, statement) = copy
            .lines()
            .enumerate()
            .find(|(_, line)| line.contains("local first_value"))
            .unwrap();
        let body = index as u32 + 1;
        let staged_col = statement.find("local").unwrap() as u32 + 1;
        let original = prefix.lines().count() as u32;
        let original_col = prefix.rsplit('\n').next().unwrap().len() as u32 + 1;
        for (line, col, expected) in [
            (body, staged_col, (original, original_col)),
            (body + 1, 3, (original + 1, 3)),
            (body - 1, 2, (body - 1, 2)),
        ] {
            for position in [
                format!("{file}:{line}.{col}-{line}.{}", col + 1),
                format!("{file}({line},{col})"),
            ] {
                let output = format!("{position}: TypeError: wrong type");
                let errors = diagnostics::parse(&output, &stage.0, &maps);
                assert_eq!(errors.len(), 1, "{output}");
                let error = &errors[0];
                assert_eq!(
                    (error.line, error.col),
                    (expected.0, Some(expected.1)),
                    "{output}"
                );
                assert_eq!(
                    error.message.starts_with("mp API declaration:"),
                    line < body
                );
            }
        }
    }
}

#[test]
fn gnu_errors_distinguish_declaration_from_body_and_redact_paths() {
    let stage = Stage::create().unwrap();
    let file = "scripts/sub/a.luau";
    let source = "--!strict\nreturn {}\n";
    let map = stage
        .write(file, source, lex::trivia(source, 0).unwrap())
        .unwrap();
    let maps = BTreeMap::from([(file, map)]);
    let absolute = stage.0.join(file);
    let path = absolute.display();
    let body = MP_API_DECLARATION.lines().count() + 2;
    let warning = format!("{path}:3.7-3.8: LocalUnused: unused mp");
    assert!(diagnostics::parse(&warning, &stage.0, &maps).is_empty());
    let parens = format!("{path}({body}, 6): TypeError: wrong type");
    let parsed = diagnostics::parse(&parens, &stage.0, &maps);
    assert_eq!(parsed.len(), 1);
    assert_eq!(parsed[0].file, file);
    assert_eq!((parsed[0].line, parsed[0].col), (2, Some(6)));
    assert_eq!(parsed[0].to_json()["col"], 6);
    assert!(!parsed[0].to_json().to_string().contains("mp-luau-"));
    let output = format!(
        "{warning}\n{path}:{body}.7-{body}.8: TypeError: Expected number in {path}\n\
         ./{file}:3.4-3.5: SyntaxError: bad declaration\n\
         {file}:{body}.1-{body}.8: TypeError: see '/private/other/module.luau'"
    );
    let errors = diagnostics::parse(&output, &stage.0, &maps);
    assert_eq!(errors.len(), 3);
    assert!(
        errors[2]
            .message
            .starts_with("mp API declaration: SyntaxError")
    );
    assert!(errors.iter().all(|d| d.file == file));
    assert_eq!((errors[0].line, errors[0].col), (2, Some(1)));
    assert_eq!((errors[1].line, errors[1].col), (2, Some(7)));
    assert_eq!((errors[2].line, errors[2].col), (3, Some(4)));
    assert_eq!(errors[1].to_json()["line"], 2);
    assert_eq!(errors[1].to_json()["col"], 7);
    assert!(errors.iter().any(|d| d.message.contains("Expected number")));
    for error in errors {
        assert!(!error.message.contains("mp-luau-"));
        assert!(!error.message.contains("/private/"));
    }
}

#[test]
fn rewrites_only_literal_calls_and_keeps_trivia() {
    let prefix = r#"--!strict
-- require("missing")
local a = 'require("missing")'
local b = [==[require("missing")]==]
local c = `require("missing")`
--[=[ require("missing") ]=]
obj.require("missing")
local x = require -- keep this
    ( --[[and this]] "#;
    let source = format!("{prefix}'./lib/./math.luau')\nreturn x\n");
    let copy = imports::rewrite(
        "scripts/controllers/inner/main.luau",
        &source,
        lex::trivia(&source, 0).unwrap(),
        |name| name == "scripts/lib/math.luau",
    )
    .unwrap();
    assert_eq!(copy, format!("{prefix}\"../../lib/math\")\nreturn x\n"));
    for target in ["../bad", "a//b", "/bad", "C:/bad", "missing"] {
        let call = format!("require('{target}')");
        let (_, code, _) = imports::rewrite("scripts/a.luau", &call, 0, |_| false).unwrap_err();
        let expected = if target == "missing" {
            "MP_SCRIPT_TYPE"
        } else {
            "MP_SCRIPT_REQUIRE_ESCAPE"
        };
        assert_eq!(code, expected);
    }
}

#[test]
fn leading_mode_conflicts_are_fatal_and_reports_are_capped() {
    let names: Vec<_> = (0..10).rev().map(|i| format!("scripts/{i}.luau")).collect();
    let files: Vec<_> = names
        .iter()
        .enumerate()
        .map(|(i, name)| {
            let source = if i % 2 == 0 {
                "--!strict\r\n--[[note]]\r\n--!nocheck\r\nreturn {}"
            } else {
                "--!strict\n-- note\n--!nonstrict\nreturn {}"
            };
            (name.as_str(), source)
        })
        .collect();
    for verbose in [false, true] {
        let stage = check(&files, verbose);
        assert_eq!(stage["ok"], false);
        assert_eq!(stage["diagnostic_count"], 10);
        let shown = stage["diagnostics"].as_array().unwrap();
        assert_eq!(shown.len(), if verbose { 10 } else { 8 });
        for (i, d) in shown.iter().enumerate() {
            assert_eq!(d["file"], format!("scripts/{i}.luau"));
            assert_eq!(d["code"], "MP_SCRIPT_STRICT_CONFLICT");
            assert_eq!(d["line"], 3);
        }
    }
}

#[cfg(unix)]
#[test]
fn discovery_skips_symlinked_files_directories_and_cycles() {
    use std::os::unix::fs::symlink;

    let project = Stage::create().unwrap();
    let outside = Stage::create().unwrap();
    let scripts = project.0.join("scripts");
    fs::create_dir(&scripts).unwrap();
    let bad = outside.0.join("bad.luau");
    fs::write(&bad, "not a script").unwrap();
    symlink(&bad, scripts.join("escape.luau")).unwrap();
    symlink(&outside.0, scripts.join("external")).unwrap();
    symlink(&scripts, scripts.join("cycle")).unwrap();
    let (ok, stage) = run_script_stage(&project.0, true);
    assert!(ok, "{stage}");
    assert_eq!(stage["files_checked"], 0);
}

#[cfg(unix)]
#[test]
fn transport_is_optional_until_probe_then_fails_closed() {
    use std::os::unix::fs::PermissionsExt;
    use std::process::Command;

    // Only a child test process gets the isolated PATH and temporary directory.
    const CHILD: &str = "MP_TEST_SCRIPT_TRANSPORT";
    if let Ok(mode) = std::env::var(CHILD) {
        let stage = check(&[("scripts/a.luau", "--!strict\nreturn {}\n")], true);
        if mode == "absent" {
            assert_eq!(stage["luau_analyze"], "not_installed");
            assert_eq!(stage["ok"], true);
        } else {
            assert_eq!(stage["luau_analyze"], "error", "{stage}");
            assert_eq!(stage["ok"], false);
            assert_eq!(stage["diagnostic_count"], 1);
            let d = &stage["diagnostics"][0];
            assert_eq!(d["code"], "MP_SCRIPT_TYPE");
            assert!(
                d["message"]
                    .as_str()
                    .unwrap()
                    .contains("without a recognized error")
            );
        }
        return;
    }
    let sandbox = Stage::create().unwrap();
    let temp = sandbox.0.join("temp");
    fs::create_dir(&temp).unwrap();
    let tool = sandbox.0.join("luau-analyze");
    for mode in ["absent", "failed"] {
        if mode == "failed" {
            fs::write(
                &tool,
                r#"#!/bin/sh
if [ "$1" = --help ]; then exit 0; fi
echo "$PWD: unrecognized" >&2
exit 7
"#,
            )
            .unwrap();
            fs::set_permissions(&tool, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "script_check::tests::transport_is_optional_until_probe_then_fails_closed",
            ])
            .env(CHILD, mode)
            .env("PATH", &sandbox.0)
            .env("TMPDIR", &temp)
            .output()
            .unwrap();
        let stdout = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && stdout.contains("1 passed"),
            "{output:?}"
        );
        assert_eq!(fs::read_dir(&temp).unwrap().count(), 0);
    }
}

#[test]
fn single_file_check_and_empty_dir_guard() {
    let stage = Stage::create().unwrap();
    let single = stage.0.join("solo.luau");
    fs::write(&single, "--!strict\nreturn {}\n").unwrap();
    let (code, stage_json, _luau) =
        super::run_script_single_file_with_options(&single, &stage.0, false, false);
    assert_eq!(code, 0, "{stage_json}");
    assert_eq!(stage_json["files_checked"], 1, "{stage_json}");

    let empty = Stage::create().unwrap();
    let code_empty = super::run_cli(&empty.0, false, false, false).unwrap();
    assert_eq!(code_empty, 1);
}
