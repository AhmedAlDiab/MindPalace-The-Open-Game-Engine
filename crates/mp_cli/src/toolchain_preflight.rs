//! Upfront toolchain component preflight, doctor prerequisite probes, and
//! shared toolchain-keyed Cargo target cache / `sccache` auto-detection.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MissingComponent {
    pub name: &'static str,
    pub remediation: &'static str,
}

/// Minimum supported Rust compiler version (`1.96.0`).
pub(crate) const MIN_RUSTC_VERSION: (u32, u32, u32) = (1, 96, 0);

#[derive(Clone, Debug)]
pub(crate) struct DoctorExtras {
    pub rustfmt: Option<String>,
    pub clippy: Option<String>,
    pub cargo_ndk: Option<String>,
    pub jdk: Option<String>,
    pub java: Option<String>,
    pub jdk_ok: bool,
    pub rustc_ok: bool,
    pub linux: crate::doctor_linux::LinuxDesktopProbes,
    pub sccache: Option<String>,
    pub shared_target_dir: Option<String>,
    pub ndk_llvm_error: Option<String>,
}

impl DoctorExtras {
    pub fn warnings(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.rustfmt.is_none() || self.clippy.is_none() {
            let mut missing = Vec::new();
            if self.rustfmt.is_none() {
                missing.push("rustfmt");
            }
            if self.clippy.is_none() {
                missing.push("clippy");
            }
            out.push(format!(
                "missing Rust component(s) {} (needed for `mp check`): rustup component add rustfmt clippy",
                missing.join(", ")
            ));
        }
        if !self.rustc_ok {
            out.push(
                "rustc < 1.96.0 (or not found): run `rustup toolchain install 1.96.0`".to_owned(),
            );
        }
        out.extend(self.linux.warnings());
        if self.cargo_ndk.is_none() {
            out.push(
                "cargo-ndk not found (needed for Android builds): cargo install cargo-ndk --locked"
                    .to_owned(),
            );
        }
        if let Some(err) = &self.ndk_llvm_error {
            out.push(err.clone());
        }
        if !self.jdk_ok {
            if self.java.is_some() && self.jdk.is_none() {
                out.push(
                    "JRE found without javac; install full JDK 21 and set JAVA_HOME".to_owned(),
                );
            } else {
                out.push(
                    "JDK 17 or 21 not found (needed for Android Gradle builds): install Temurin JDK 21 and set JAVA_HOME"
                        .to_owned(),
                );
            }
        }
        out
    }

    pub fn insert_json(&self, report: &mut Value) {
        report["rustfmt"] = json!(self.rustfmt);
        report["clippy"] = json!(self.clippy);
        report["cargo_ndk"] = json!(self.cargo_ndk);
        report["jdk"] = json!(self.jdk);
        report["java"] = json!(self.java);
        report["jdk_ok"] = json!(self.jdk_ok);
        report["rustc_ok"] = json!(self.rustc_ok);
        self.linux.insert_json(report);
        report["sccache"] = json!(self.sccache);
        report["shared_target_dir"] = json!(self.shared_target_dir);
    }
}

/// Probe `rustfmt` and `clippy` up front before running `mp check` Cargo stages.
pub(crate) fn check_rust_components() -> Vec<MissingComponent> {
    check_rust_components_with(|args| {
        Command::new("cargo")
            .args(args)
            .output()
            .is_ok_and(|o| o.status.success())
    })
}

pub(crate) fn check_rust_components_with(
    mut probe: impl FnMut(&[&str]) -> bool,
) -> Vec<MissingComponent> {
    let mut missing = Vec::new();
    if !probe(&["fmt", "--version"]) {
        missing.push(MissingComponent {
            name: "rustfmt",
            remediation: "rustup component add rustfmt",
        });
    }
    if !probe(&["clippy", "--version"]) {
        missing.push(MissingComponent {
            name: "clippy",
            remediation: "rustup component add clippy",
        });
    }
    missing
}

pub(crate) fn probe_doctor_extras() -> DoctorExtras {
    let rustfmt = tool_first_line("rustfmt", &["--version"])
        .or_else(|| tool_first_line("cargo", &["fmt", "--version"]));
    let clippy = tool_first_line("cargo", &["clippy", "--version"]);
    let cargo_ndk = tool_first_line("cargo", &["ndk", "--version"]);
    let jdk = tool_first_line("javac", &["-version"]);
    let java = tool_first_line("java", &["-version"]);
    let jdk_ok = jdk.as_deref().is_some_and(is_supported_jdk);
    let rustc_ok = tool_first_line("rustc", &["--version"])
        .as_deref()
        .is_some_and(is_supported_rustc);
    let linux = crate::doctor_linux::LinuxDesktopProbes::probe();
    let sccache = tool_first_line("sccache", &["--version"]);
    let shared_target_dir = shared_target_dir().map(|p| p.display().to_string());
    let ndk_llvm_error = crate::android_toolchain::ndk()
        .filter(|path| path.is_dir())
        .and_then(|path| crate::android_toolchain::probe_ndk_llvm_tools(&path).err());
    DoctorExtras {
        rustfmt,
        clippy,
        cargo_ndk,
        jdk,
        java,
        jdk_ok,
        rustc_ok,
        linux,
        sccache,
        shared_target_dir,
        ndk_llvm_error,
    }
}

/// Parse `rustc X.Y.Z ...` into `(major, minor, patch)`.
pub(crate) fn parse_rustc_version(line: &str) -> Option<(u32, u32, u32)> {
    let token = line.split_whitespace().nth(1)?;
    let core = token.split('-').next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    Some((major, minor, patch))
}

/// Return `true` when `line` reports `rustc >= 1.96.0`.
pub(crate) fn is_supported_rustc(line: &str) -> bool {
    parse_rustc_version(line).is_some_and(|v| v >= MIN_RUSTC_VERSION)
}

pub(crate) fn is_supported_jdk(version_line: &str) -> bool {
    version_line
        .split(|c: char| !c.is_ascii_digit())
        .find(|s| !s.is_empty())
        .and_then(|s| s.parse::<u32>().ok())
        .is_some_and(|major| major >= 17)
}

pub(crate) fn tool_first_line(program: &str, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    if !output.status.success() {
        return None;
    }
    let text = if output.stdout.is_empty() {
        String::from_utf8_lossy(&output.stderr)
    } else {
        String::from_utf8_lossy(&output.stdout)
    };
    text.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .map(str::to_owned)
}

pub(crate) fn is_engine_workspace(root: &Path) -> bool {
    root.ancestors()
        .any(|dir| dir.join("crates/mp_cli/Cargo.toml").is_file())
}

/// Compute toolchain-keyed shared target directory (`<cache>/mindpalace/target/<hash>`).
pub(crate) fn shared_target_dir() -> Option<PathBuf> {
    let output = Command::new("rustc").arg("-vV").output().ok()?;
    if !output.status.success() {
        return None;
    }
    let fp = fnv1a_hex(&output.stdout);
    let base = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
        .unwrap_or_else(std::env::temp_dir);
    Some(base.join("mindpalace").join("target").join(fp))
}

/// Apply shared toolchain-keyed `CARGO_TARGET_DIR` and optional `sccache`
/// strictly when `CARGO_TARGET_DIR` is unset, `MP_NO_SHARED_CACHE != 1`, and
/// `root` is outside the engine workspace.
pub(crate) fn apply_cargo_cache_env(cmd: &mut Command, root: &Path) {
    if std::env::var("MP_NO_SHARED_CACHE").as_deref() == Ok("1") || is_engine_workspace(root) {
        return;
    }
    if std::env::var_os("CARGO_TARGET_DIR").is_none()
        && let Some(dir) = shared_target_dir()
    {
        cmd.env("CARGO_TARGET_DIR", dir);
    }
    if std::env::var_os("RUSTC_WRAPPER").is_none() && sccache_available() {
        cmd.env("RUSTC_WRAPPER", "sccache");
    }
}

pub(crate) fn sccache_available() -> bool {
    Command::new("sccache")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
}

fn fnv1a_hex(bytes: &[u8]) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in bytes {
        hash ^= u64::from(b);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("{hash:016x}")
}

#[cfg(test)]
mod tests {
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
    }

    #[test]
    fn rustc_version_parser_checks_msrv() {
        assert_eq!(
            parse_rustc_version("rustc 1.96.0 (abc1234 2026-06-01)"),
            Some((1, 96, 0))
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
}
