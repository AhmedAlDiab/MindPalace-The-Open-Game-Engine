//! `mp test`: compact, structured Cargo diagnostics for agents.
use std::path::Path;

use serde_json::{Value, json};

use crate::CliError;
use crate::rust_tools::{CargoStage, cargo_scope, run_cargo};

pub(crate) fn run(
    path: &Path,
    clippy: bool,
    filter: Option<&str>,
    release: bool,
    json_output: bool,
    verbose: bool,
) -> Result<u8, CliError> {
    let Some(scope) = cargo_scope(path) else {
        return Err(CliError::asset(format!(
            "{} has no Cargo.toml",
            path.display()
        )));
    };
    let mut test_args = vec![
        "test".to_owned(),
        "--quiet".to_owned(),
        "--message-format=json".to_owned(),
    ];
    scope.add_lock_args(&mut test_args);
    scope.add_package_args(&mut test_args);
    if release {
        test_args.push("--release".to_owned());
    }
    test_args.push("--".to_owned());
    if let Some(filter) = filter.filter(|value| !value.is_empty()) {
        if filter.starts_with('-') {
            // libtest treats a leading-dash substring as an option unless its
            // option parser is explicitly terminated first.
            test_args.push("--".to_owned());
        }
        test_args.push((*filter).to_owned());
    }
    let tests = run_cargo(&scope.root, &test_args);
    let clippy_result = if tests.ok && clippy {
        let mut args = vec![
            "clippy".to_owned(),
            "--quiet".to_owned(),
            "--message-format=json".to_owned(),
            "--all-targets".to_owned(),
        ];
        scope.add_lock_args(&mut args);
        scope.add_package_args(&mut args);
        if release {
            args.push("--release".to_owned());
        }
        args.extend(["--".to_owned(), "-D".to_owned(), "warnings".to_owned()]);
        Some(run_cargo(&scope.root, &args))
    } else {
        None
    };
    let failed = if !tests.ok {
        Some((if tests.toolchain { 4 } else { 1 }, &tests, "test"))
    } else {
        clippy_result
            .as_ref()
            .filter(|result| !result.ok)
            .map(|result| (if result.toolchain { 4 } else { 1 }, result, "clippy"))
    };
    let ok = failed.is_none();
    let mut report = json!({
        "ok": ok,
        "command": "test",
        "path": scope.root.display().to_string(),
        "release": release,
        "filter": filter,
        "tests": counts_json(&tests),
        "clippy": clippy_result.as_ref().map(counts_json),
        "diagnostics": failed.map(|(_, stage, name)| diagnostics_json(name, stage, verbose)),
    });
    if let Some((code, _, name)) = failed {
        crate::failure_fields(&mut report, code, &format!("cargo {name} failed"));
    }
    if json_output {
        crate::print_json_with(&report, verbose);
    } else {
        println!(
            "{}: {} passed, {} failed, {} ignored",
            scope.root.display(),
            tests.counts.passed,
            tests.counts.failed,
            tests.counts.ignored
        );
        if let Some((_, stage, _)) = failed {
            for diagnostic in &stage.diagnostics {
                eprintln!("{diagnostic}");
            }
        }
    }
    if let Some((code, _, name)) = failed {
        return Err(CliError {
            code,
            message: format!("cargo {name} failed"),
            report: None,
            json_emitted: json_output,
        });
    }
    Ok(0)
}

fn counts_json(stage: &CargoStage) -> Value {
    json!({
        "passed": stage.counts.passed,
        "failed": stage.counts.failed,
        "ignored": stage.counts.ignored,
        "ok": stage.ok,
    })
}

fn diagnostics_json(name: &str, stage: &CargoStage, verbose: bool) -> Value {
    json!({
        "stage": name,
        "toolchain": stage.toolchain,
        "items": if verbose { stage.diagnostics.clone() } else { stage.diagnostics.iter().take(2).cloned().collect() },
    })
}
