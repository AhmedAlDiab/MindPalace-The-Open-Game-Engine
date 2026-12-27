//! `mp verify-levels`: parallel deterministic level solvability verification.

use std::path::Path;

use serde_json::json;

use crate::{CliError, print_json, print_json_verbose};

pub struct VerifyLevelsOptions<'a> {
    pub path: &'a Path,
    pub filter: Option<&'a str>,
    pub jobs: Option<usize>,
    pub json_output: bool,
    pub verbose: bool,
}

/// Entry point for `mp verify-levels [PATH]`.
pub fn run(opts: VerifyLevelsOptions<'_>) -> Result<u8, CliError> {
    if opts.jobs == Some(0) {
        return Err(CliError::validation("--jobs must be at least 1"));
    }
    let resolved;
    let target = if opts.path.is_dir() {
        resolved = crate::project::resolve_scene(opts.path)?;
        resolved.as_path()
    } else {
        opts.path
    };
    if let Some((root, package)) = crate::project::compiled_runner(target) {
        let mut args = Vec::new();
        if let Some(f) = opts.filter {
            args.extend(["--filter".into(), f.into()]);
        }
        if let Some(j) = opts.jobs {
            args.extend(["--jobs".into(), j.to_string()]);
        }
        if opts.json_output {
            args.push("--json".into());
        }
        if opts.verbose {
            args.push("--verbose".into());
        }
        return crate::run_compiled(&root, &package, "verify-levels", args);
    }

    // Declarative-only projects have no compiled GamePlugin solver.
    let value = json!({
        "failed": 0,
        "failures": [],
        "ok": true,
        "passed": 0,
        "skipped": true,
        "reason": "no compiled solver",
        "total": 0,
    });
    crate::stage_guard::assert_skipped_stages_declared(&value, &["verify-levels"])?;
    if opts.json_output {
        if opts.verbose {
            print_json_verbose(&value);
        } else {
            print_json(&value);
        }
    } else {
        println!("verify-levels ok: 0/0 passed (no compiled solver)");
    }
    Ok(0)
}
