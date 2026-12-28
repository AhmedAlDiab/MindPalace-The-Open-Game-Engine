//! Integration tests for cross-OS native `mp verify-artifacts`.

use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

static DIRS: AtomicUsize = AtomicUsize::new(0);

fn mp() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn fixture_dir() -> PathBuf {
    let n = DIRS.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("mp-verify-artifacts-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create fixture dir");
    dir
}

fn make_elf64(aligns: &[u64]) -> Vec<u8> {
    let mut buf = vec![0u8; 64 + aligns.len() * 56];
    buf[0..4].copy_from_slice(b"\x7fELF");
    buf[4] = 2; // 64-bit
    buf[5] = 1; // little-endian
    buf[32..40].copy_from_slice(&64u64.to_le_bytes()); // e_phoff
    buf[54..56].copy_from_slice(&56u16.to_le_bytes()); // e_phentsize
    buf[56..58].copy_from_slice(&(aligns.len() as u16).to_le_bytes()); // e_phnum
    for (i, &align) in aligns.iter().enumerate() {
        let off = 64 + i * 56;
        buf[off..off + 4].copy_from_slice(&1u32.to_le_bytes()); // PT_LOAD
        buf[off + 48..off + 56].copy_from_slice(&align.to_le_bytes());
    }
    buf
}

fn build_stored_zip(entries: &[(&str, &[u8], bool)], apk_sig_block: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let mut cd = Vec::new();
    for &(name, data, align_16k) in entries {
        let name_bytes = name.as_bytes();
        let header_pos = out.len();
        let extra_len = if align_16k {
            let unaligned = header_pos + 30 + name_bytes.len();
            let rem = unaligned % 0x4000;
            if rem == 0 { 0 } else { 0x4000 - rem }
        } else {
            0
        };
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes()); // stored
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        out.extend_from_slice(&(extra_len as u16).to_le_bytes());
        out.extend_from_slice(name_bytes);
        out.resize(out.len() + extra_len, 0);
        out.extend_from_slice(data);

        cd.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&20u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(data.len() as u32).to_le_bytes());
        cd.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u16.to_le_bytes());
        cd.extend_from_slice(&0u32.to_le_bytes());
        cd.extend_from_slice(&(header_pos as u32).to_le_bytes());
        cd.extend_from_slice(name_bytes);
    }
    if apk_sig_block {
        out.extend_from_slice(&[0u8; 8]);
        out.extend_from_slice(b"APK Sig Block 42");
    }
    let cd_off = out.len();
    let cd_size = cd.len();
    out.extend_from_slice(&cd);
    out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    out.extend_from_slice(&(cd_size as u32).to_le_bytes());
    out.extend_from_slice(&(cd_off as u32).to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

#[test]
fn verify_artifacts_valid_signed_apk_and_aab_pass() {
    let dir = fixture_dir();
    let good_so = make_elf64(&[0x4000, 0x4000, 0x4000, 0x4000]);

    // v1 signed APK
    let apk_v1 = dir.join("signed_v1.apk");
    std::fs::write(
        &apk_v1,
        build_stored_zip(
            &[
                ("lib/arm64-v8a/libgame.so", &good_so, true),
                ("META-INF/CERT.RSA", b"sig", false),
            ],
            false,
        ),
    )
    .unwrap();
    let out = Command::new(mp())
        .args([
            "verify-artifacts",
            apk_v1.to_str().unwrap(),
            "--require-abi",
            "arm64-v8a",
            "--require-signed",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(0), "{out:?}");
    let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(json["ok"], true);
    assert_eq!(json["signed"], true);
    assert_eq!(json["abis"], serde_json::json!(["arm64-v8a"]));

    // v2 APK Signing Block
    let apk_v2 = dir.join("signed_v2.apk");
    std::fs::write(
        &apk_v2,
        build_stored_zip(&[("lib/arm64-v8a/libgame.so", &good_so, true)], true),
    )
    .unwrap();
    let out_v2 = Command::new(mp())
        .args([
            "verify-artifacts",
            apk_v2.to_str().unwrap(),
            "--require-signed",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(out_v2.status.code(), Some(0), "{out_v2:?}");

    // AAB with base/lib/arm64-v8a/
    let aab = dir.join("app.aab");
    std::fs::write(
        &aab,
        build_stored_zip(&[("base/lib/arm64-v8a/libgame.so", &good_so, false)], false),
    )
    .unwrap();
    let out_aab = Command::new(mp())
        .args([
            "verify-artifacts",
            aab.to_str().unwrap(),
            "--require-abi",
            "arm64-v8a",
            "--allow-unsigned",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(out_aab.status.code(), Some(0), "{out_aab:?}");
    let json_aab: serde_json::Value = serde_json::from_slice(&out_aab.stdout).unwrap();
    assert_eq!(json_aab["abis"], serde_json::json!(["arm64-v8a"]));

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn verify_artifacts_rejects_misaligned_missing_abi_unsigned_oversize_and_missing_file() {
    let dir = fixture_dir();
    let good_so = make_elf64(&[0x4000, 0x4000]);
    let bad_so = make_elf64(&[0x4000, 0x1000]);

    let misaligned = dir.join("bad_align.apk");
    std::fs::write(
        &misaligned,
        build_stored_zip(&[("lib/arm64-v8a/libgame.so", &bad_so, true)], true),
    )
    .unwrap();
    let o1 = Command::new(mp())
        .args(["verify-artifacts", misaligned.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert_eq!(o1.status.code(), Some(3), "{o1:?}");

    let unsigned = dir.join("unsigned.apk");
    std::fs::write(
        &unsigned,
        build_stored_zip(&[("lib/arm64-v8a/libgame.so", &good_so, true)], false),
    )
    .unwrap();
    let o2 = Command::new(mp())
        .args([
            "verify-artifacts",
            unsigned.to_str().unwrap(),
            "--require-signed",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(o2.status.code(), Some(3), "{o2:?}");

    let o3 = Command::new(mp())
        .args([
            "verify-artifacts",
            unsigned.to_str().unwrap(),
            "--allow-unsigned",
            "--require-abi",
            "x86_64",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(o3.status.code(), Some(3), "{o3:?}");

    let o4 = Command::new(mp())
        .args([
            "verify-artifacts",
            unsigned.to_str().unwrap(),
            "--allow-unsigned",
            "--max-bytes",
            "100",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(o4.status.code(), Some(3), "{o4:?}");

    let missing = dir.join("does_not_exist.apk");
    let o5 = Command::new(mp())
        .args(["verify-artifacts", missing.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert_eq!(o5.status.code(), Some(2), "{o5:?}");

    let _ = std::fs::remove_dir_all(&dir);
}
