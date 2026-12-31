use super::*;

#[test]
fn preflight_reports_missing_components_with_remediation() {
    let none = check_rust_components_with(|_| false);
    assert_eq!(none.len(), 2);
    assert!(none.iter().any(|m| m.remediation.contains("rustfmt")));
    assert!(none.iter().any(|m| m.remediation.contains("clippy")));

    let only_clippy = check_rust_components_with(|args| args[0] == "clippy");
    assert_eq!(only_clippy.len(), 1);
    assert_eq!(only_clippy[0].name, "rustfmt");

    assert!(check_rust_components_with(|_| true).is_empty());
}

#[test]
fn jdk_version_parser_accepts_17_and_21() {
    assert!(is_supported_jdk("javac 17.0.12"));
    assert!(is_supported_jdk("javac 21.0.5"));
    assert!(!is_supported_jdk("javac 11.0.22"));
    assert!(!is_supported_jdk("no version here"));
    assert_eq!(parse_jdk_major("openjdk version \"21.0.5\""), Some(21));
    assert_eq!(parse_jdk_major("no version here"), None);
}

#[test]
fn rustc_version_parser_checks_msrv() {
    assert_eq!(
        parse_rustc_version("rustc 1.96.0 (abc1234 2026-06-01)"),
        Some((1, 96, 0))
    );
    assert_eq!(
        MIN_RUSTC_VERSION,
        parse_msrv_triple(crate::scaffold::SCAFFOLD_RUST_VERSION)
    );
    assert!(is_supported_rustc("rustc 1.96.0 (abc1234 2026-06-01)"));
    assert!(is_supported_rustc("rustc 1.100.1 (def5678 2026-10-01)"));
    assert!(!is_supported_rustc("rustc 1.95.0 (old)"));
    assert!(!is_supported_rustc("not rustc"));
}

#[test]
fn warns_when_jre_present_without_javac() {
    let extras = DoctorExtras {
        rustfmt: Some("rustfmt 1.0".to_owned()),
        clippy: Some("clippy 0.1".to_owned()),
        cargo_ndk: Some("cargo-ndk 4.0".to_owned()),
        jdk: None,
        java: Some("openjdk version \"21.0.5\"".to_owned()),
        jdk_ok: false,
        rustc_ok: true,
        linux: crate::doctor_linux::LinuxDesktopProbes::probe(),
        sccache: None,
        shared_target_dir: None,
        ndk_llvm_error: None,
        android_targets: vec![
            "aarch64-linux-android".to_owned(),
            "x86_64-linux-android".to_owned(),
        ],
    };
    let warnings = extras.warnings();
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("JRE found without javac; install full JDK 21")),
        "{warnings:?}"
    );
}

#[test]
fn warns_when_java_and_javac_majors_mismatch() {
    let extras = DoctorExtras {
        rustfmt: Some("rustfmt 1.0".to_owned()),
        clippy: Some("clippy 0.1".to_owned()),
        cargo_ndk: Some("cargo-ndk 4.0".to_owned()),
        jdk: Some("javac 17.0.12".to_owned()),
        java: Some("openjdk version \"21.0.5\"".to_owned()),
        jdk_ok: false,
        rustc_ok: true,
        linux: crate::doctor_linux::LinuxDesktopProbes::probe(),
        sccache: None,
        shared_target_dir: None,
        ndk_llvm_error: None,
        android_targets: vec![
            "aarch64-linux-android".to_owned(),
            "x86_64-linux-android".to_owned(),
        ],
    };
    let warnings = extras.warnings();
    assert!(
        warnings
            .iter()
            .any(|w| w.contains("major versions differ") && w.contains("21") && w.contains("17")),
        "{warnings:?}"
    );
}

#[test]
fn warns_with_remediation_when_rustfmt_or_clippy_missing() {
    let mut extras = DoctorExtras {
        rustfmt: None,
        clippy: Some("clippy 0.1".to_owned()),
        cargo_ndk: Some("cargo-ndk 4.0".to_owned()),
        jdk: Some("javac 21.0.5".to_owned()),
        java: Some("openjdk version \"21.0.5\"".to_owned()),
        jdk_ok: true,
        rustc_ok: true,
        linux: crate::doctor_linux::LinuxDesktopProbes::probe(),
        sccache: None,
        shared_target_dir: None,
        ndk_llvm_error: None,
        android_targets: vec![
            "aarch64-linux-android".to_owned(),
            "x86_64-linux-android".to_owned(),
        ],
    };
    assert!(
        extras
            .warnings()
            .iter()
            .any(|w| w.contains("rustup component add rustfmt clippy"))
    );
    extras.rustfmt = Some("rustfmt 1.0".to_owned());
    assert!(
        !extras
            .warnings()
            .iter()
            .any(|w| w.contains("rustup component add rustfmt clippy"))
    );
}

#[test]
fn android_target_preflight_reports_exact_rustup_command() {
    let installed = vec!["aarch64-linux-android".to_owned()];
    assert!(check_android_targets_with(&installed, crate::build_inputs::Abi::Arm64V8a).is_ok());
    let err = check_android_targets_with(&installed, crate::build_inputs::Abi::X86_64)
        .expect_err("missing x86_64 target should fail");
    assert!(
        err.contains("rustup target add x86_64-linux-android"),
        "{err}"
    );
    let err_all = check_android_targets_with(&[], crate::build_inputs::Abi::All)
        .expect_err("missing all targets should fail");
    assert!(
        err_all.contains("rustup target add aarch64-linux-android x86_64-linux-android"),
        "{err_all}"
    );
}
