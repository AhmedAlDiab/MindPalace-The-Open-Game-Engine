//! Integration tests for `mp build web` and `mp doctor --web`.

#[path = "web_build/ceilings.rs"]
mod ceilings;
#[path = "web_build/compress_assets.rs"]
mod compress_assets;
#[path = "web_build/doctor.rs"]
mod doctor;
#[path = "web_build/failures.rs"]
mod failures;
#[path = "fake_exe/mod.rs"]
mod fake_exe;
#[path = "web_build/fake_tools.rs"]
mod fake_tools;
#[path = "web_build/helpers.rs"]
mod helpers;
#[path = "web_build/portal.rs"]
mod portal;
#[path = "web_build/preflight.rs"]
mod preflight;
#[path = "web_build/recovery.rs"]
mod recovery;
#[path = "web_build/single_file.rs"]
mod single_file;
#[path = "web_build/toolchain.rs"]
mod toolchain;
#[path = "web_build/workspace_and_pruning.rs"]
mod workspace_and_pruning;
