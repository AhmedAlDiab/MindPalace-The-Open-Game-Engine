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
    for row in [
        "`cargo test --workspace --locked` (M11.5.9, default profile) | **926 passed, 0 failed** on each of Rust `1.96.0` and `1.100.1` |",
        "`cargo test --workspace --locked --release` (M11.5.9) | **925 passed, 0 failed** on each of Rust `1.96.0` and `1.100.1` |",
        "`cargo fmt --all -- --check` + `cargo clippy --workspace --all-targets --locked -- -D warnings` | M11.5.9 passed on Rust `1.96.0` and `1.100.1` |",
        "zero-allocation suites (M11.5.9, release) | **9/9 ok, 12 tests passed, 0 allocations**",
        "| Android | M11.5.9 release signing | Both builds reported `release_signing=debug-fallback`. Locally debug-signed artifacts are unsuitable for publishing. |",
        "| Android | M11.5.9 `arm64-v8a` APK alignment | Both APKs passed `zipalign -c -P 16 4` with `4/4` ELF `LOAD` segments at `0x4000`. |",
        "| `m2_arcade` | M11.5.9 `arm64-v8a` APK / AAB / symbols | 4,572,370 B / 9,003,116 B / 4,005,710 B |",
        "| `m4_hybrid_3d` | M11.5.9 `arm64-v8a` APK / AAB / symbols | 4,030,266 B / 7,823,234 B / 3,423,728 B |",
    ] {
        assert!(metrics.contains(row), "README missing {row}");
    }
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
    for token in [
        "9 automated",
        "ed1947465865795a",
        "f55156021c8928ca",
        "04f1d8d81584f121",
        "< 5,000,000 B (~4.77 MiB)",
        "MIT",
        "Apache",
        "Skill pack v20",
        "8ed991603807e071",
    ] {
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
                "Pack v20 identity is `8ed991603807e071`",
                "seven path/body",
                "fixed order",
                "Legacy v19 recognition requires",
                "both version `19` and digest `2929876d354a8082`",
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
                "54 assigned IDs",
            ][..],
        ),
        (
            "ARCHITECTURE.md",
            &["Determinism & `state_hash` Boundary", "resume latches"][..],
        ),
        (
            "GAME_DEV_GUIDE.md",
            &["128-unit", "8,192", "dropped_colliders"][..],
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
