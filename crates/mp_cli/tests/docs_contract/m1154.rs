use super::*;

#[test]
fn release_metrics_and_host_contracts_stay_current() {
    let readme = read(&public_readme().unwrap());
    for token in [
        "9/9 ok",
        "9 automated",
        "891 passed, 0 failed",
        "4,572,114 B",
        "9,002,169 B",
        "4,026,554 B",
        "ed1947465865795a",
        "f55156021c8928ca",
        "04f1d8d81584f121",
        "< 5,000,000 B (~4.77 MiB)",
        "AAB",
        "MIT",
        "Apache",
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
