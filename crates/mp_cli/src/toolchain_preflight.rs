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

#[derive(Clone, Debug)]
pub(crate) struct DoctorExtras {
    pub rustfmt: Option<String>,
    pub clippy: Option<String>,
    pub cargo_ndk: Option<String>,
    pub jdk: Option<String>,
    pub jdk_ok: bool,
    pub sccache: Option<String>,
    pub shared_target_dir: Option<String>,
}

impl DoctorExtras {
    pub fn warnings(&self) -> Vec<String> {
        let mut out = Vec::new();
        if self.cargo_ndk.is_none() {
            out.push(
                "cargo-ndk not found (needed for Android builds): cargo install cargo-ndk --locked"
                    .to_owned(),
            );
        }
        if !self.jdk_ok {
            out.push(
                "JDK 17 or 21 not found (needed for Android Gradle builds): install Temurin JDK 21 and set JAVA_HOME"
                    .to_owned(),
            );
        }
        out
    }

    pub fn insert_json(&self, report: &mut Value) {
        report["rustfmt"] = json!(self.rustfmt);
        report["clippy"] = json!(self.clippy);
        report["cargo_ndk"] = json!(self.cargo_ndk);
        report["jdk"] = json!(self.jdk);
        report["jdk_ok"] = json!(self.jdk_ok);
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
    let rustfmt = tool_first_line("cargo", &["fmt", "--version"]);
    let clippy = tool_first_line("cargo", &["clippy", "--version"]);
    let cargo_ndk = tool_first_line("cargo", &["ndk", "--version"]);
    let jdk = tool_first_line("javac", &["-version"]);
    let jdk_ok = jdk.as_deref().is_some_and(is_supported_jdk);
    let sccache = tool_first_line("sccache", &["--version"]);
    let shared_target_dir = shared_target_dir().map(|p| p.display().to_string());
    DoctorExtras {
        rustfmt,
        clippy,
        cargo_ndk,
        jdk,
        jdk_ok,
        sccache,
        shared_target_dir,
    }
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
}
