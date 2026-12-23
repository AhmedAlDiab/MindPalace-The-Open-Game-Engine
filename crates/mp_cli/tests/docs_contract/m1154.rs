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
        "Each run covered 174 harnesses, 151 nonempty",
        "| Rust | Workspace profile | Harnesses | Passed | Failed | Ignored |",
        "| `1.96.0` | debug | 174 | 1,345 | 0 | 0 |",
        "| `1.96.0` | release | 174 | 1,344 | 0 | 0 |",
        "| `1.100.1` | debug | 174 | 1,345 | 0 | 0 |",
        "No full release workspace run on Rust `1.100.1`",
        "Each workspace run passed 7/7 distinct Java 21 scenarios",
        "`cargo fmt --all -- --check` passed on Rust `1.96.0`",
        "`cargo clippy --workspace --all-targets --locked -- -D warnings` passed on both compilers",
        "On each compiler, 13/13 release zero-allocation suites passed (20/20 tests)",
        "zero Rust heap allocations after warm-up",
        "`mp_script` recorded `rust_allocs=0` and a 0 B Lua memory delta over 600 ticks",
        "2×2 matrix of Rust `1.96.0` and `1.100.1` × debug and release (20/20 checks)",
        "Four additional direct checks of optimized Star Sweeper builds also passed",
        "| Star Sweeper, replay | `ed1947465865795a` |",
        "| Star Sweeper, no input | `f55156021c8928ca` |",
        "| Fresh `2d-arcade` scaffold | `04f1d8d81584f121` |",
        "| 2D physics world | `7b0025d3cffb17d5` |",
        "| Luau state | `a323325b725f8342` |",
        "`mp bench --physics` run averaged **0.27 ms/step** at 256 bodies",
        "`arm64-v8a` example APKs (M18.1)",
        "| Base `m2_arcade` | 4,683,386 B (4.68 MB) | Enforced: `< 5,000,000 B (~4.77 MiB)` |",
        "| Opt-in scripting | 5,763,905 B (5.76 MB) | Measured separately: `< 6 MB`, not a size gate |",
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
        "Nine integration suites run 12 tests",
        "observed zero Rust heap allocations in the measured warmed paths",
        "motion (`zero_allocation_motion`)",
        "collision (`zero_allocation_collision`)",
        "graphics resource reuse",
        "do not measure allocations during rendering or on the GPU",
    ] {
        assert!(hot_loops.contains(claim), "Architecture missing {claim}");
    }
    for token in ["MIT", "Apache", "Skill pack v32", "2c5b4205d6194c68"] {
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
                "Pack v32 identity is `2c5b4205d6194c68`",
                "seven path/body",
                "fixed order",
                "Legacy v22 recognition requires",
                "both version `22` and digest `2529117f38b85996`",
                "its version header alone is",
                "insufficient",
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
            ][..],
        ),
        (
            "ARCHITECTURE.md",
            &["Determinism & `state_hash` Boundary", "resume latches"][..],
        ),
        (
            "GAME_DEV_GUIDE.md",
            &[
                "128-unit",
                "8,192",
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
            ][..],
        ),
        (
            "AI_AGENT_WORKFLOW.md",
            &["Pack v32 (`2c5b4205d6194c68`)", "references/rust-api.md"][..],
        ),
    ] {
        let text = read(&repo_root().join("docs").join(page));
        for token in tokens {
            assert!(text.contains(token), "{page} missing {token}");
        }
    }
    let workflow = read(&repo_root().join(".github/workflows/ci.yml"));
    assert!(workflow.contains("cargo ndk -t arm64-v8a --platform 27 clippy --locked"));
    assert!(workflow.contains("toolchain: \"1.96.0\""));
    let contributing = read(&repo_root().join("CONTRIBUTING.md"));
    assert!(contributing.contains("nine zero-allocation suites"));
    assert!(contributing.contains("--test zero_allocation_motion"));
    assert!(contributing.contains("< 5,000,000 B (~4.77 MiB)"));
}
