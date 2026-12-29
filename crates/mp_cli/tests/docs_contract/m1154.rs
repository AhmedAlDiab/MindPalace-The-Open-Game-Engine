use mp_runtime::collision::{
    CELL_SIZE, GRID_TABLE_SIZE, MAX_CELL_ENTRIES, MAX_CELLS_PER_COLLIDER, MAX_COLLIDERS,
    MAX_OVERFLOW,
};

use super::*;

fn section_text(text: &str, heading: &str) -> String {
    let mut lines = text.lines();
    assert!(lines.any(|line| line == heading), "missing {heading}");
    lines
        .take_while(|line| !line.starts_with('#'))
        .flat_map(str::split_whitespace)
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn release_metrics_and_host_contracts_stay_current() {
    let readme = read(&public_readme().unwrap());
    let metrics = section_text(&readme, "## Verified benchmarks & metrics");
    for claim in [
        "`cargo test --workspace --locked` (add `--release` for release builds)",
        "Each measured Rust `1.96.0` run covered 188 harnesses, 165 nonempty, with 0 failed or ignored",
        "| Rust | Workspace profile | Harnesses | Passed | Failed | Ignored |",
        "| `1.96.0` | debug | 188 | 1,519 | 0 | 0 |",
        "| `1.96.0` | release | 188 | 1,518 | 0 | 0 |",
        "| `1.100.1` | debug | — | 1,519 | — | — |",
        "No full release workspace run on Rust `1.100.1`",
        "Each workspace run passed 7/7 distinct Java 21 scenarios",
        "`cargo fmt --all -- --check` passed on Rust `1.96.0`",
        "`cargo clippy --workspace --all-targets --locked -- -D warnings` passed on both compilers",
        "On each compiler, 18/18 release zero-allocation suites passed (31/31 tests; 36/36 suite runs across `1.96.0` and `1.100.1`).",
        "zero Rust heap allocations after warm-up",
        "`mp_script` recorded `rust_allocs=0` and a 0 B Lua memory delta over 600 ticks across both `zero_allocation` and `verb_allocations`",
        "2×2 matrix of Rust `1.96.0` and `1.100.1` × debug and release (24/24 checks via `scripts/verify-determinism-matrix.sh`)",
        "| Star Sweeper, replay | `ed1947465865795a` |",
        "| Star Sweeper, no input | `f55156021c8928ca` |",
        "| Fresh `2d-arcade` scaffold | `04f1d8d81584f121` |",
        "| 2D physics world | `fa0e4d70d541df7e` |",
        "| Luau state | `a323325b725f8342` |",
        "| `Collider2d` + `Material2d` scene | `9e9b590658d43904` |",
        "`mp bench --physics` run averaged **0.27 ms/step** at 256 bodies",
        "`arm64-v8a` example APKs (M18.1",
        "| Base `m2_arcade` (M18.1) | 4,683,386 B (4.68 MB) | Enforced: `< 5,000,000 B` (~4.77 MiB) |",
        "| Opt-in scripting (M18.1) | 5,763,905 B (5.76 MB) | Measured separately: `< 6,000,000 B`, not a size gate |",
        "The scripting APK passed `zipalign -c -P 16 4` with `4/4 LOAD` segments aligned to `0x4000`",
        "`--allow-debug-signing` for local checks",
        "Never publish an artifact marked `release_signing=debug-fallback`",
    ] {
        assert!(metrics.contains(claim), "README missing {claim}");
    }
    assert!(
        !metrics.contains("| `1.100.1` | release |"),
        "targeted release checks are not a full Rust 1.100.1 workspace run"
    );
    assert!(
        !metrics.contains("174 harnesses") && !metrics.contains("151 nonempty"),
        "README still claims stale harness counts"
    );
    assert!(
        !metrics.contains("| `1.100.1` | debug | 188 |"),
        "unmeasured Rust 1.100.1 harness count must not be copied from 1.96.0"
    );
    let verification = section_text(
        &read(&repo_root().join("CHANGELOG.md")),
        "### Verification (M11.5.9)",
    );
    for claim in [
        "On each of Rust `1.96.0` and `1.100.1`, 926 workspace tests passed in the default profile and 925 passed in release.",
        "All 12 release tests across nine zero-allocation suites passed with zero observed Rust heap allocations.",
        "Both Android builds reported `release_signing=debug-fallback`. These locally debug-signed artifacts are unsuitable for publishing.",
        "| Example | `arm64-v8a` APK | AAB | Symbols |",
        "| `m2_arcade` | 4,572,370 B | 9,003,116 B | 4,005,710 B |",
        "| `m4_hybrid_3d` | 4,030,266 B | 7,823,234 B | 3,423,728 B |",
    ] {
        assert!(verification.contains(claim), "CHANGELOG missing {claim}");
    }
    let artifacts = section_text(
        &read(&repo_root().join("docs/ANDROID_AND_MONETIZATION.md")),
        "### Measured artifacts",
    );
    for claim in [
        "Both M11.5.9 release builds reported `release_signing=debug-fallback` in JSON after verification with `--allow-debug-signing`. These locally debug-signed artifacts are unsuitable for publishing.",
        "To reproduce the M11.5.9 measurements, explicitly select Android NDK `28.2.13676358` with Rust `1.96.0`, `cargo-ndk` `4.1.2` and API level `27`.",
        "| Verified | Artifact | `arm64-v8a` APK | AAB | symbols |",
        "| Verified | `m2_arcade` (base, M18.1) | **4,683,386 B** | — | — |",
        "| Verified | `m2_arcade` (base, M11.5.9) | **4,572,370 B** | 9,003,116 B | 4,005,710 B |",
        "| Verified | `m4_hybrid_3d` (M11.5.9) | **4,030,266 B** | 7,823,234 B | 3,423,728 B |",
    ] {
        assert!(artifacts.contains(claim), "Android docs missing {claim}");
    }
    let hot_loops = section_text(
        &read(&repo_root().join("docs/ARCHITECTURE.md")),
        "## Zero-allocation hot loops",
    );
    for claim in [
        "18 integration suites run 31 tests",
        "observed zero Rust heap allocations in the measured warmed paths",
        "motion (`zero_allocation_motion`)",
        "collision (`zero_allocation_collision`)",
        "mp_core/zero_allocation_3d",
        "mp_render/zero_allocation",
        "mp_render_3d/zero_allocation_phase3a",
        "ui_capacity_zero_alloc",
        "verb_allocations",
        "do not measure allocations during rendering or on the GPU",
        "`zero_allocation_grid`",
        "warmed `PhysicsWorld2D::step`",
        "`mp_mobile_kit`",
        "`mp_script`",
    ] {
        assert!(hot_loops.contains(claim), "Architecture missing {claim}");
    }
    for token in ["MIT", "Apache", "Skill pack v33", "e358374612ad2af9"] {
        assert!(readme.contains(token), "README missing {token}");
    }
    for page in docs_pages() {
        let text = read(&repo_root().join("docs").join(&page));
        for stale in [
            "1781c3e031c5840f",
            "8/8 ok",
            "5.0 MiB",
            "eight locked release allocation",
        ] {
            assert!(!text.contains(stale), "{page} contains {stale}");
        }
    }
    for (page, tokens) in [
        (
            "CLI_REFERENCE.md",
            &[
                "Pack v33 identity is `e358374612ad2af9`",
                "seven path/body",
                "fixed order",
                "Legacy v22 recognition requires",
                "both version `22` and digest `2529117f38b85996`",
                "its version header alone is",
                "insufficient",
                "174 runtime entities (30 authored)",
                "`:app:verifyApk`",
                "`llvm-readelf`",
                "`zipalign -c -P 16 4`",
                "Scene revision conflict (`REV_MISMATCH`)",
                "`0`-`5`",
            ][..],
        ),
        (
            "ANDROID_AND_MONETIZATION.md",
            &[
                "64-event",
                "take_ad_event",
                "take_consent_event",
                "fresh status",
                "PlayerHost alone",
                "61 assigned IDs",
                "isMusicActive()",
            ][..],
        ),
        (
            "ARCHITECTURE.md",
            &[
                "Determinism & `state_hash` Boundary",
                "resume latches",
                "0x0001–0x004E",
            ][..],
        ),
        (
            "GAME_DEV_GUIDE.md",
            &[
                "dropped_colliders",
                "mp.spawn(prefab,x,y)",
                "mp.set_frame(id,frame)",
                "mp.tween_pos(id,x,y,seconds)",
                "mp.ui_create_badge(name,label)",
                "mp.ui_color(name,r,g,b,a)",
                "mp.camera_set_position(x,y)",
                "mp.tile_set(id,col,row,ascii)",
                "mp.storage_set(key,value)",
                "mp.play_sfx(clip,gain?,pitch?,bus?)",
                "mp.play_note(wave,hz,seconds,gain?,bus?)",
                "mp.scene_push(path)",
                "luau-analyze",
                "decode_ad_event",
                "app.safe_area()",
                "isMusicActive()",
            ][..],
        ),
        (
            "AI_AGENT_WORKFLOW.md",
            &[
                "Pack v33 (`e358374612ad2af9`)",
                "references/rust-api.md",
                "`0`-`5`",
                "REV_MISMATCH",
            ][..],
        ),
    ] {
        let text = read(&repo_root().join("docs").join(page));
        for token in tokens {
            assert!(text.contains(token), "{page} missing {token}");
        }
    }
    let collision = section_text(
        &read(&repo_root().join("docs/GAME_DEV_GUIDE.md")),
        "## Collision broadphase limits",
    );
    for claim in [
        "`CollisionWorld` (in `mp_runtime`)".to_owned(),
        format!("{CELL_SIZE}-unit cells"),
        format!("{} hash buckets", comma_usize(GRID_TABLE_SIZE)),
        format!("{} grid entries", comma_usize(MAX_CELL_ENTRIES)),
        format!("{} collider slots", comma_usize(MAX_COLLIDERS)),
        format!("more than {MAX_CELLS_PER_COLLIDER} cells"),
        format!("{MAX_OVERFLOW}-slot overflow list"),
        "grid entry capacity is exhausted".to_owned(),
    ] {
        assert!(
            collision.contains(claim.as_str()),
            "GAME_DEV_GUIDE.md collision limits missing `{claim}`"
        );
    }
    let workflow = read(&repo_root().join(".github/workflows/ci.yml"));
    assert!(workflow.contains("cargo ndk -t arm64-v8a --platform 27 clippy --locked"));
    assert!(workflow.contains("toolchain: \"1.96.0\""));
    let contributing = read(&repo_root().join("CONTRIBUTING.md"));
    for claim in [
        "18 zero-allocation suites",
        "18/18 suites, 31/31 tests",
        "--test zero_allocation_motion",
        "mindpalace-core",
        "mindpalace-render",
        "ui_capacity_zero_alloc",
        "verb_allocations",
        "verify-determinism-matrix.sh",
        "< 5,000,000 B (~4.77 MiB)",
    ] {
        assert!(
            contributing.contains(claim),
            "CONTRIBUTING.md missing `{claim}`"
        );
    }
    let getting_started = read(&repo_root().join("docs/GETTING_STARTED.md"));
    for claim in [
        "18/18 suites, 31/31 tests",
        "mp_core/zero_allocation_3d",
        "mp_render/zero_allocation",
        "mp_render_3d/zero_allocation_phase3a",
        "ui_capacity_zero_alloc",
        "verb_allocations",
        "24/24 determinism matrix",
        "1,519 debug",
        "1,518 release",
    ] {
        assert!(
            getting_started.contains(claim),
            "GETTING_STARTED.md missing `{claim}`"
        );
    }
    let llms = read(&repo_root().join("llms.txt"));
    assert!(
        !llms.contains("Priority 5.5.3"),
        "llms.txt contains stale planning target"
    );
    assert!(
        llms.contains(
            "0 Rust heap allocations in 18/18 `--release --locked` zero-allocation suites (31/31 tests)"
        ),
        "llms.txt missing zero-allocation suite claim"
    );
}
