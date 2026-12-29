use super::*;

/// Body of `heading` up to the next markdown heading, whitespace-joined.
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
fn architecture_3d_status_is_current() {
    let text = read(&repo_root().join("docs").join("ARCHITECTURE.md"));
    let section = section_text(&text, "## 3D status (M12.1)");
    for token in [
        "mp_render_3d",
        "fit_design",
        "capture_validation",
        "first_gpu_error",
        "take_gpu_error",
        "verifyApk",
        "single-ABI",
        "< 5,000,000 B",
        "LoadOp::Load",
        "Depth32Float",
        "MsaaTarget3D",
    ] {
        assert!(section.contains(token), "3D status section missing {token}");
    }
}

#[test]
fn readme_and_changelog_describe_m121() {
    let readme = read(&public_readme().unwrap());
    for token in [
        "3D status (M12.1)",
        "Skill pack v33",
        "e358374612ad2af9",
        "fit_design",
        "verifyApk",
        "single-ABI",
    ] {
        assert!(readme.contains(token), "README missing {token}");
    }
    let changelog = read(&repo_root().join("CHANGELOG.md"));
    for heading in ["### Added (M12.1)", "### Fixed (M12.1)"] {
        assert!(changelog.contains(heading), "CHANGELOG missing {heading}");
    }
    let verification = section_text(&changelog, "### Verification (M12.1)");
    for claim in [
        "946 workspace tests passed in the default profile and 945 passed in release.",
        "All 12 release tests across nine zero-allocation suites passed with zero observed Rust heap allocations.",
        "raw `mp schema digest` stayed at 1,712 bytes.",
    ] {
        assert!(
            verification.contains(claim),
            "M12.1 verification section missing `{claim}`"
        );
    }
    let fixture_len =
        std::fs::read(repo_root().join("crates/mp_cli/tests/fixtures/schema-digest.txt"))
            .expect("read schema-digest fixture")
            .len();
    assert!(
        fixture_len <= 2_048,
        "schema-digest fixture {fixture_len} B exceeds 2,048 B ceiling"
    );
}
