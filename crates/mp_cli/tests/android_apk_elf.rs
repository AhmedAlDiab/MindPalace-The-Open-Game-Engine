//! Contract and fixture checks for the APK ELF completeness gate.
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};
static DIRS: AtomicUsize = AtomicUsize::new(0);
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}
fn temp_dir(tag: &str) -> PathBuf {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!(
        "mp-android-apk-elf-{}-{tag}-{n}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp fixture dir");
    dir
}
fn script() -> Option<PathBuf> {
    let path = repo_root().join("scripts").join("verify-apk-elf.py");
    if !path.is_file() {
        return None;
    }
    let probe = Command::new("python3").arg("--version").output().ok()?;
    probe.status.success().then_some(path)
}
struct ElfSpec {
    shoff: u64,
    shnum: u16,
    shentsize: u16,
    ptype: u32,
    poffset: u64,
    pfilesz: u64,
    len: usize,
}
impl Default for ElfSpec {
    fn default() -> Self {
        Self {
            shoff: 0,
            shnum: 0,
            shentsize: 64,
            ptype: 1,
            poffset: 0,
            pfilesz: 120,
            len: 120,
        }
    }
}
fn elf(spec: &ElfSpec) -> Vec<u8> {
    let mut buf = vec![0u8; spec.len.max(120)];
    buf[0..6].copy_from_slice(&[0x7f, b'E', b'L', b'F', 2, 1]);
    buf[0x20..0x30].copy_from_slice(&[64u64.to_le_bytes(), spec.shoff.to_le_bytes()].concat());
    buf[0x36..0x3A].copy_from_slice(&[56u16.to_le_bytes(), 1u16.to_le_bytes()].concat());
    buf[0x3A..0x3C].copy_from_slice(&spec.shentsize.to_le_bytes());
    buf[0x3C..0x3E].copy_from_slice(&spec.shnum.to_le_bytes());
    buf[64..68].copy_from_slice(&spec.ptype.to_le_bytes());
    buf[72..80].copy_from_slice(&spec.poffset.to_le_bytes());
    buf[96..104].copy_from_slice(&spec.pfilesz.to_le_bytes());
    buf
}
fn run_script(script: &Path, flag: &str, path: &Path) -> Output {
    Command::new("python3")
        .arg(script)
        .arg(flag)
        .arg(path)
        .output()
        .expect("python3 runs")
}
fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}
fn zip_apk(apk: &Path, entries: &[(&str, &Path)]) {
    let mut command = Command::new("python3");
    command.arg("-c").arg(
        "import sys, zipfile\n\
         z = zipfile.ZipFile(sys.argv[1], 'w')\n\
         for i in range(2, len(sys.argv), 2):\n\
             z.write(sys.argv[i + 1], sys.argv[i])\n\
         z.close()\n",
    );
    command.arg(apk);
    for (name, path) in entries {
        command.arg(name).arg(path);
    }
    let output = command.output().expect("python3 runs");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}
#[test]
fn all_android_shells_ship_the_elf_gate() {
    let root = repo_root();
    let shells = [
        "crates/mp_cli/templates/android/app/build.gradle.kts",
        "examples/m0_surface/android/app/build.gradle.kts",
        "examples/m2_arcade/android/app/build.gradle.kts",
        "examples/m4_hybrid_3d/android/app/build.gradle.kts",
    ];
    for shell in shells {
        let text = std::fs::read_to_string(root.join(shell))
            .unwrap_or_else(|error| panic!("read {shell}: {error}"));
        for needle in [
            "class VerifyApkTask",
            "verifyDebugApk",
            "verifyReleaseApk",
            "\"verifyApk\"",
            "mpVerifyVariant",
            "invalid mpVerifyVariant",
            "onlyIf",
            "failure == null",
            "PT_LOAD",
            "p_type",
            "e_shoff",
            "e_shnum",
            "e_shentsize",
            "1_048_576",
            "ZipFile",
            "lib/",
            ".so",
            "finalizedBy",
            "corrupt ELF",
            "truncated section headers",
            "PT_LOAD segment out of bounds",
            "no PT_LOAD segments",
            "exact 1 MiB truncation",
            "no .so entries under lib/",
            "mpSplits",
            "mpBundleRequested",
            "AAB builds require mpAbis=all",
        ] {
            assert!(text.contains(needle), "{shell} missing token {needle}");
        }
    }
}
#[test]
fn fixture_script_rejects_truncated_section_headers() {
    let Some(script) = script() else {
        return;
    };
    let dir = temp_dir("section-headers");
    let valid = dir.join("valid.elf");
    std::fs::write(&valid, elf(&ElfSpec::default())).unwrap();
    let valid_run = run_script(&script, "--elf", &valid);
    assert!(valid_run.status.success(), "{}", stderr(&valid_run));

    let truncated = dir.join("truncated.elf");
    std::fs::write(
        &truncated,
        elf(&ElfSpec {
            shoff: 120,
            shnum: 1,
            shentsize: 64,
            ..ElfSpec::default()
        }),
    )
    .unwrap();
    let truncated_run = run_script(&script, "--elf", &truncated);
    assert_eq!(
        truncated_run.status.code(),
        Some(1),
        "{}",
        stderr(&truncated_run)
    );
    assert!(
        stderr(&truncated_run).contains("truncated section headers"),
        "{}",
        stderr(&truncated_run)
    );

    let beyond = dir.join("beyond.elf");
    std::fs::write(
        &beyond,
        elf(&ElfSpec {
            shoff: 121,
            shnum: 0,
            ..ElfSpec::default()
        }),
    )
    .unwrap();
    let beyond_run = run_script(&script, "--elf", &beyond);
    assert_eq!(beyond_run.status.code(), Some(1), "{}", stderr(&beyond_run));
    assert!(
        stderr(&beyond_run).contains("truncated section headers"),
        "{}",
        stderr(&beyond_run)
    );
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn fixture_script_rejects_missing_and_corrupt_so() {
    let Some(script) = script() else {
        return;
    };
    let dir = temp_dir("apk");
    let dex = dir.join("classes.dex");
    std::fs::write(&dex, b"dex\n035\0").unwrap();
    let valid_so = dir.join("libgame.so");
    std::fs::write(&valid_so, elf(&ElfSpec::default())).unwrap();
    let corrupt_so = dir.join("corrupt.so");
    std::fs::write(&corrupt_so, b"not-elf").unwrap();

    let missing = dir.join("missing.apk");
    zip_apk(&missing, &[("classes.dex", &dex)]);
    let missing_run = run_script(&script, "--apk", &missing);
    assert_eq!(
        missing_run.status.code(),
        Some(1),
        "{}",
        stderr(&missing_run)
    );
    assert!(
        stderr(&missing_run).contains("no .so entries under lib/"),
        "{}",
        stderr(&missing_run)
    );

    let corrupt = dir.join("corrupt.apk");
    zip_apk(&corrupt, &[("lib/arm64-v8a/libgame.so", &corrupt_so)]);
    let corrupt_run = run_script(&script, "--apk", &corrupt);
    assert_eq!(
        corrupt_run.status.code(),
        Some(1),
        "{}",
        stderr(&corrupt_run)
    );
    assert!(
        stderr(&corrupt_run).contains("corrupt ELF"),
        "{}",
        stderr(&corrupt_run)
    );

    let good = dir.join("good.apk");
    zip_apk(&good, &[("lib/arm64-v8a/libgame.so", &valid_so)]);
    let good_run = run_script(&script, "--apk", &good);
    assert!(good_run.status.success(), "{}", stderr(&good_run));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fixture_script_enforces_load_segments_and_mib_guard() {
    let Some(script) = script() else {
        return;
    };
    let dir = temp_dir("load");
    let no_load = dir.join("no-load.elf");
    std::fs::write(
        &no_load,
        elf(&ElfSpec {
            ptype: 0,
            ..ElfSpec::default()
        }),
    )
    .unwrap();
    let run = run_script(&script, "--elf", &no_load);
    assert_eq!(run.status.code(), Some(1), "{}", stderr(&run));
    assert!(
        stderr(&run).contains("no PT_LOAD segments"),
        "{}",
        stderr(&run)
    );

    let out_of_bounds = dir.join("oob.elf");
    std::fs::write(
        &out_of_bounds,
        elf(&ElfSpec {
            poffset: 116,
            pfilesz: 8,
            ..ElfSpec::default()
        }),
    )
    .unwrap();
    let run = run_script(&script, "--elf", &out_of_bounds);
    assert_eq!(run.status.code(), Some(1), "{}", stderr(&run));
    assert!(
        stderr(&run).contains("PT_LOAD segment out of bounds"),
        "{}",
        stderr(&run)
    );

    let mib = dir.join("mib.elf");
    std::fs::write(
        &mib,
        elf(&ElfSpec {
            len: 1_048_576,
            ..ElfSpec::default()
        }),
    )
    .unwrap();
    let run = run_script(&script, "--elf", &mib);
    assert_eq!(run.status.code(), Some(1), "{}", stderr(&run));
    assert!(
        stderr(&run).contains("exact 1 MiB truncation"),
        "{}",
        stderr(&run)
    );
    let _ = std::fs::remove_dir_all(&dir);
}
