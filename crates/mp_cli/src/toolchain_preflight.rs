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

const fn parse_msrv_triple(version: &str) -> (u32, u32, u32) {
    let bytes = version.as_bytes();
    let mut parts = [0u32; 3];
    let mut part = 0usize;
    let mut i = 0usize;
    while i < bytes.len() && part < 3 {
        let b = bytes[i];
        if b == b'.' {
            part += 1;
        } else if b.is_ascii_digit() {
            parts[part] = parts[part] * 10 + (b - b'0') as u32;
        }
        i += 1;
    }
    (parts[0], parts[1], parts[2])
}

/// Minimum supported Rust compiler version derived from [`crate::scaffold::SCAFFOLD_RUST_VERSION`].
pub(crate) const MIN_RUSTC_VERSION: (u32, u32, u32) =
    parse_msrv_triple(crate::scaffold::SCAFFOLD_RUST_VERSION);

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
    pub android_targets: Vec<String>,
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
            let msrv = crate::scaffold::SCAFFOLD_RUST_VERSION;
            out.push(format!(
                "rustc < {msrv} (or not found): run `rustup toolchain install {msrv}`"
            ));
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
        let missing_targets =
            missing_android_targets_for(&self.android_targets, crate::build_inputs::Abi::All);
        if !missing_targets.is_empty() {
            out.push(format!(
                "missing Android rustup target(s) {}; run `rustup target add {}`",
                missing_targets.join(", "),
                missing_targets.join(" ")
            ));
        }
        if !self.jdk_ok {
            if self.java.is_some() && self.jdk.is_none() {
                out.push(
                    "JRE found without javac; install full JDK 21 and set JAVA_HOME".to_owned(),
                );
            } else if let Some((java_major, jdk_major)) =
                jdk_major_mismatch(self.java.as_deref(), self.jdk.as_deref())
            {
                out.push(format!(
                    "Java runtime {java_major} and javac {jdk_major} major versions differ; install a matching JDK 17 or newer and set JAVA_HOME"
                ));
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
        report["android_targets"] = json!(self.android_targets);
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
    let (java_exe, javac_exe) = resolve_java_pair();
    let jdk = tool_first_line_path(
        javac_exe.as_deref().unwrap_or(Path::new("javac")),
        &["-version"],
    );
    let java = tool_first_line_path(
        java_exe.as_deref().unwrap_or(Path::new("java")),
        &["-version"],
    );
    let java_ok = java.as_deref().is_none_or(is_supported_jdk);
    let jdk_ok = jdk.as_deref().is_some_and(is_supported_jdk)
        && java_ok
        && jdk_major_mismatch(java.as_deref(), jdk.as_deref()).is_none();
    let rustc_ok = tool_first_line("rustc", &["--version"])
        .as_deref()
        .is_some_and(is_supported_rustc);
    let linux = crate::doctor_linux::LinuxDesktopProbes::probe();
    let sccache = tool_first_line("sccache", &["--version"]);
    let shared_target_dir = shared_target_dir().map(|p| p.display().to_string());
    let ndk_llvm_error = crate::android_toolchain::ndk()
        .filter(|path| path.is_dir())
        .and_then(|path| crate::android_toolchain::probe_ndk_llvm_tools(&path).err());
    let android_targets = installed_android_targets();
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
        android_targets,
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

/// Extract the Java major version from a `java -version` or `javac -version` line.
pub(crate) fn parse_jdk_major(version_line: &str) -> Option<u32> {
    version_line
        .split(|c: char| !c.is_ascii_digit())
        .find(|s| !s.is_empty())
        .and_then(|s| s.parse::<u32>().ok())
}

fn jdk_major_mismatch(java: Option<&str>, jdk: Option<&str>) -> Option<(u32, u32)> {
    let java_major = java.and_then(parse_jdk_major)?;
    let jdk_major = jdk.and_then(parse_jdk_major)?;
    (java_major != jdk_major).then_some((java_major, jdk_major))
}

pub(crate) fn is_supported_jdk(version_line: &str) -> bool {
    parse_jdk_major(version_line).is_some_and(|major| major >= 17)
}

fn platform_exe_name(program: &str) -> String {
    format!("{program}{}", std::env::consts::EXE_SUFFIX)
}

fn canonical_executable(path: PathBuf) -> PathBuf {
    std::fs::canonicalize(&path).unwrap_or(path)
}

fn resolve_path_executable(program: &str) -> Option<PathBuf> {
    let name = platform_exe_name(program);
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(|dir| dir.join(&name))
        .find(|candidate| candidate.is_file())
        .map(canonical_executable)
}

fn resolve_java_pair() -> (Option<PathBuf>, Option<PathBuf>) {
    let java = resolve_path_executable("java");
    let sibling_javac = java.as_ref().and_then(|path| {
        let candidate = path.parent()?.join(platform_exe_name("javac"));
        if candidate.is_file() {
            Some(canonical_executable(candidate))
        } else {
            None
        }
    });
    let javac = sibling_javac.or_else(|| resolve_path_executable("javac"));
    (java, javac)
}

/// Resolve the `javac` executable, preferring the sibling of the resolved
/// `java` binary over an unrelated `javac` elsewhere on `PATH`.
pub(crate) fn resolve_javac_executable() -> Option<PathBuf> {
    resolve_java_pair().1
}

fn tool_first_line_path(program: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new(program).args(args).output().ok()?;
    first_line_of_output(output)
}

fn first_line_of_output(output: std::process::Output) -> Option<String> {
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

pub(crate) fn tool_first_line(program: &str, args: &[&str]) -> Option<String> {
    tool_first_line_path(Path::new(program), args)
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

/// Required Rust target triples for an Android [`crate::build_inputs::Abi`].
pub(crate) fn required_android_targets(abi: crate::build_inputs::Abi) -> &'static [&'static str] {
    match abi {
        crate::build_inputs::Abi::Arm64V8a => &["aarch64-linux-android"],
        crate::build_inputs::Abi::X86_64 => &["x86_64-linux-android"],
        crate::build_inputs::Abi::All => &["aarch64-linux-android", "x86_64-linux-android"],
    }
}

/// Return the missing Android Rust target triples from `installed`.
pub(crate) fn missing_android_targets_for(
    installed: &[String],
    abi: crate::build_inputs::Abi,
) -> Vec<&'static str> {
    required_android_targets(abi)
        .iter()
        .copied()
        .filter(|req| !installed.iter().any(|t| t == req))
        .collect()
}

/// Probe installed Android Rust targets via `rustup target list --installed`.
pub(crate) fn installed_android_targets() -> Vec<String> {
    let Ok(output) = Command::new("rustup")
        .args(["target", "list", "--installed"])
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .map(str::trim)
        .filter(|line| line.ends_with("-linux-android"))
        .map(str::to_owned)
        .collect()
}

/// Verify required Android rustup targets are installed for `abi`, or return
/// an actionable error containing the exact `rustup target add ...` command.
pub(crate) fn check_android_targets(abi: crate::build_inputs::Abi) -> Result<(), String> {
    let installed = installed_android_targets();
    check_android_targets_with(&installed, abi)
}

pub(crate) fn check_android_targets_with(
    installed: &[String],
    abi: crate::build_inputs::Abi,
) -> Result<(), String> {
    let missing = missing_android_targets_for(installed, abi);
    if missing.is_empty() {
        return Ok(());
    }
    Err(format!(
        "missing Android rustup target(s): {}; run `rustup target add {}`",
        missing.join(", "),
        missing.join(" ")
    ))
}

#[cfg(test)]
#[path = "toolchain_preflight_tests.rs"]
mod tests;
