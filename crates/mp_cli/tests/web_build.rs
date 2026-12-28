//! Integration tests for `mp build web` and `mp doctor --web`.

#[path = "web_build/doctor.rs"]
mod doctor;
#[path = "web_build/helpers.rs"]
mod helpers;
#[path = "web_build/preflight.rs"]
mod preflight;
#[path = "web_build/recovery.rs"]
mod recovery;

#[cfg(unix)]
#[path = "web_build/failures.rs"]
mod failures;
#[cfg(unix)]
#[path = "web_build/fake_tools.rs"]
mod fake_tools;
#[cfg(unix)]
#[path = "web_build/toolchain.rs"]
mod toolchain;

#[cfg(not(unix))]
#[test]
fn unix_web_build_suites_skipped_on_non_unix() {
    eprintln!("[SKIP] web_build unix suites (failures, fake_tools, toolchain) require unix");
}
