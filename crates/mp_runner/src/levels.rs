//! Deterministic parallel level verification runner (`game verify-levels`).

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use mp_runtime::{GamePlugin, LevelFailure, LevelSolveOutcome, LevelSpec, evaluate_level};
use serde::Serialize;

use crate::host::{Args, RunnerError, print_json_capped};

/// KV-cache-stable JSON report emitted by `mp verify-levels --json`.
///
/// Field declaration order is alphabetical to match `serde_json::json!` maps.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct VerifyLevelsReport {
    /// Failed.
    pub failed: usize,
    /// Failures.
    pub failures: Vec<LevelFailure>,
    /// Whether success flag is enabled.
    pub ok: bool,
    /// Passed.
    pub passed: usize,
    /// Total.
    pub total: usize,
}

/// Run `plugin`'s level solver deterministically across up to `jobs` threads.
///
/// Output ordering always matches `plugin.levels()` regardless of worker scheduling.
/// Panicking solvers are caught and reported as unsolvable failures.
pub fn verify_plugin_levels<G: GamePlugin>(
    plugin: &G,
    filter: Option<&str>,
    jobs: Option<usize>,
) -> Result<VerifyLevelsReport, String> {
    if jobs == Some(0) {
        return Err("--jobs must be at least 1".to_owned());
    }
    let levels: Vec<LevelSpec> = plugin
        .levels()
        .into_iter()
        .filter(|spec| filter.is_none_or(|sub| spec.id.contains(sub)))
        .collect();
    let total = levels.len();
    let mut ordered_failures: Vec<Option<LevelFailure>> = vec![None; total];

    if total > 0 {
        let workers = jobs
            .unwrap_or_else(|| {
                std::thread::available_parallelism()
                    .map(usize::from)
                    .unwrap_or(1)
                    .clamp(1, 8)
            })
            .min(total);
        let next_idx = AtomicUsize::new(0);
        let slots = Mutex::new(&mut ordered_failures);
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| {
                    loop {
                        let idx = next_idx.fetch_add(1, Ordering::Relaxed);
                        if idx >= total {
                            break;
                        }
                        let spec = &levels[idx];
                        let outcome =
                            catch_unwind(AssertUnwindSafe(|| plugin.solve_level(&spec.id)))
                                .unwrap_or_else(|_| LevelSolveOutcome::Unsolvable {
                                    reason: "solver panicked".to_owned(),
                                });
                        if let Some(failure) = evaluate_level(spec, outcome)
                            && let Ok(mut guard) = slots.lock()
                        {
                            guard[idx] = Some(failure);
                        }
                    }
                });
            }
        });
    }

    let failures: Vec<LevelFailure> = ordered_failures.into_iter().flatten().collect();
    let failed = failures.len();
    let passed = total.saturating_sub(failed);
    Ok(VerifyLevelsReport {
        failed,
        failures,
        ok: failed == 0,
        passed,
        total,
    })
}

pub(crate) fn run_verify_levels<G: GamePlugin + Default>(
    raw: &[String],
) -> Result<(), RunnerError> {
    let args = Args::parse("verify-levels", raw)?;
    let filter = args.value("--filter");
    let jobs = match args.value("--jobs") {
        Some(text) => {
            let n: usize = text
                .parse()
                .map_err(|_| RunnerError::validation(format!("invalid --jobs value: {text}")))?;
            if n == 0 {
                return Err(RunnerError::validation("--jobs must be at least 1"));
            }
            Some(n)
        }
        None => None,
    };
    let plugin = G::default();
    let report = verify_plugin_levels(&plugin, filter, jobs).map_err(RunnerError::validation)?;
    if args.flag("--json") {
        let value =
            serde_json::to_value(&report).map_err(|e| RunnerError::validation(e.to_string()))?;
        print_json_capped(&value, args.flag("--verbose"));
    } else if report.ok {
        println!(
            "verify-levels ok: {}/{} passed",
            report.passed, report.total
        );
    } else {
        println!(
            "verify-levels FAIL: {} failed / {} total",
            report.failed, report.total
        );
        for f in &report.failures {
            println!("  {} — {}", f.level, f.reason);
        }
    }
    if report.ok {
        Ok(())
    } else {
        Err(RunnerError::validation(
            "one or more levels failed verification",
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mp_runtime::GameApp;

    struct MockPuzzle;

    impl GamePlugin for MockPuzzle {
        fn register(&self, _app: &mut GameApp) {}

        fn levels(&self) -> Vec<LevelSpec> {
            vec![
                LevelSpec::new("l1_ok", Some(5)),
                LevelSpec::new("l2_over_par", Some(4)),
                LevelSpec::new("l3_unsolvable", Some(6)),
                LevelSpec::new("l4_panic", Some(3)),
            ]
        }

        fn solve_level(&self, level_id: &str) -> LevelSolveOutcome {
            match level_id {
                "l1_ok" => LevelSolveOutcome::Solved { moves: 5 },
                "l2_over_par" => LevelSolveOutcome::Solved { moves: 7 },
                "l4_panic" => panic!("boom"),
                _ => LevelSolveOutcome::Unsolvable {
                    reason: "no path".into(),
                },
            }
        }
    }

    #[test]
    fn parallel_determinism_panic_isolation_and_filter() {
        let plugin = MockPuzzle;
        let r1 = verify_plugin_levels(&plugin, None, Some(1)).unwrap();
        let r4 = verify_plugin_levels(&plugin, None, Some(4)).unwrap();
        let j1 = serde_json::to_string(&r1).unwrap();
        let j4 = serde_json::to_string(&r4).unwrap();
        assert_eq!(j1, j4);
        assert!(!r1.ok);
        assert_eq!((r1.total, r1.passed, r1.failed), (4, 1, 3));
        assert_eq!(r1.failures[0].level, "l2_over_par");
        assert_eq!(r1.failures[1].level, "l3_unsolvable");
        assert_eq!(r1.failures[2].level, "l4_panic");
        assert!(r1.failures[2].reason.contains("panicked"));

        let filtered = verify_plugin_levels(&plugin, Some("l1_"), Some(2)).unwrap();
        assert!(filtered.ok);
        assert_eq!(
            (filtered.total, filtered.passed, filtered.failed),
            (1, 1, 0)
        );

        assert!(verify_plugin_levels(&plugin, None, Some(0)).is_err());
    }
}
