//! CLI tests for `mp bake font --preset` and `--chars-file` containment.

use std::path::PathBuf;
use std::process::Command;

use serde_json::Value;

fn mp_bin() -> &'static str {
    env!("CARGO_BIN_EXE_mp")
}

fn temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mp-font-unicode-{label}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("create temp dir");
    dir
}

#[test]
fn bake_font_rejects_escaping_chars_file_and_unknown_preset() {
    let dir = temp_dir("reject");
    let proj = dir.join("proj");
    std::fs::create_dir_all(&proj).unwrap();
    // Create the escaping target on disk so containment causes rejection, not missing file.
    std::fs::write(dir.join("secret.txt"), "leaked-charset\n").unwrap();
    let dummy_ttf = proj.join("dummy.ttf");
    std::fs::write(&dummy_ttf, b"not-a-font").unwrap();

    for bad_file in [
        "../secret.txt",
        "..\\secret.txt",
        "/etc/passwd",
        "C:\\evil.txt",
        "C:evil.txt",
        "\\\\server\\share\\evil.txt",
    ] {
        let out = Command::new(mp_bin())
            .current_dir(&proj)
            .args([
                "bake",
                "font",
                dummy_ttf.to_str().unwrap(),
                "--out",
                "assets/f",
                "--chars-file",
                bad_file,
                "--json",
            ])
            .output()
            .expect("run mp bake font");
        assert_eq!(out.status.code(), Some(1), "expected exit 1 for {bad_file}");
        let j: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(j["ok"], false);
        let err = j["error"].as_str().unwrap_or("");
        assert!(
            !err.contains("No such file") && !err.contains("not found"),
            "bad_file={bad_file} should fail on containment, got: {j}"
        );
    }

    let bad_preset = Command::new(mp_bin())
        .current_dir(&proj)
        .args([
            "bake",
            "font",
            dummy_ttf.to_str().unwrap(),
            "--out",
            "assets/f",
            "--preset",
            "klingon",
            "--json",
        ])
        .output()
        .expect("run mp bake font");
    assert_eq!(bad_preset.status.code(), Some(1));
    let j: Value = serde_json::from_slice(&bad_preset.stdout).unwrap();
    assert_eq!(j["ok"], false);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn bake_font_chars_file_reads_valid_utf8_before_font_parse() {
    let dir = temp_dir("utf8");
    let dummy_ttf = dir.join("dummy.ttf");
    std::fs::write(&dummy_ttf, b"not-a-font").unwrap();
    std::fs::write(dir.join("strings.txt"), "Hello Café Привет مرحبا\n").unwrap();

    let out = Command::new(mp_bin())
        .current_dir(&dir)
        .args([
            "bake",
            "font",
            dummy_ttf.to_str().unwrap(),
            "--out",
            "assets/f",
            "--preset",
            "latin1",
            "--chars-file",
            "strings.txt",
            "--json",
        ])
        .output()
        .expect("run mp bake font");
    // Fails only at font parsing (exit 2), proving preset + chars-file succeeded.
    assert_eq!(out.status.code(), Some(2));
    let j: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(
        j["error"]
            .as_str()
            .unwrap_or("")
            .contains("could not parse")
    );

    std::fs::create_dir_all(dir.join("nested")).unwrap();
    std::fs::write(dir.join("nested/strings.txt"), "Aé\n").unwrap();
    let file_only = Command::new(mp_bin())
        .current_dir(&dir)
        .args([
            "bake",
            "font",
            dummy_ttf.to_str().unwrap(),
            "--out",
            "assets/f",
            "--chars-file",
            "nested/strings.txt",
            "--json",
        ])
        .output()
        .expect("run mp bake font");
    assert_eq!(file_only.status.code(), Some(2));
    let j: Value = serde_json::from_slice(&file_only.stdout).unwrap();
    assert!(
        j["error"]
            .as_str()
            .unwrap_or("")
            .contains("could not parse")
    );

    let _ = std::fs::remove_dir_all(&dir);
}

fn push_u16(buf: &mut Vec<u8>, v: u16) {
    buf.extend_from_slice(&v.to_be_bytes());
}
fn push_i16(buf: &mut Vec<u8>, v: i16) {
    buf.extend_from_slice(&v.to_be_bytes());
}
fn push_u32(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_be_bytes());
}
fn pad4(buf: &mut Vec<u8>) {
    while !buf.len().is_multiple_of(4) {
        buf.push(0);
    }
}

fn build_synthetic_ttf(overlapping: bool, include_fvar: bool) -> Vec<u8> {
    let pts: &[(i16, i16)] = if overlapping {
        &[(0, 0), (500, 500), (0, 500), (500, 0)]
    } else {
        &[(0, 0), (0, 500), (500, 500), (500, 0)]
    };
    let mut glyf = Vec::new();
    push_i16(&mut glyf, 1);
    push_i16(&mut glyf, 0);
    push_i16(&mut glyf, 0);
    push_i16(&mut glyf, 500);
    push_i16(&mut glyf, 500);
    push_u16(&mut glyf, (pts.len() - 1) as u16);
    push_u16(&mut glyf, 0);
    glyf.extend(std::iter::repeat_n(0x01u8, pts.len()));
    let mut px = 0i16;
    for &(x, _) in pts {
        push_i16(&mut glyf, x - px);
        px = x;
    }
    let mut py = 0i16;
    for &(_, y) in pts {
        push_i16(&mut glyf, y - py);
        py = y;
    }
    pad4(&mut glyf);
    let mut loca = Vec::new();
    push_u16(&mut loca, 0);
    push_u16(&mut loca, 0);
    push_u16(&mut loca, (glyf.len() / 2) as u16);
    let mut head = vec![0u8; 54];
    head[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    head[12..16].copy_from_slice(&0x5F0F_3CF5u32.to_be_bytes());
    head[18..20].copy_from_slice(&1000u16.to_be_bytes());
    head[40..42].copy_from_slice(&500i16.to_be_bytes());
    head[42..44].copy_from_slice(&500i16.to_be_bytes());
    let mut hhea = vec![0u8; 36];
    hhea[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    hhea[4..6].copy_from_slice(&800i16.to_be_bytes());
    hhea[6..8].copy_from_slice(&(-200i16).to_be_bytes());
    hhea[10..12].copy_from_slice(&600u16.to_be_bytes());
    hhea[34..36].copy_from_slice(&2u16.to_be_bytes());
    let mut maxp = vec![0u8; 32];
    maxp[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    maxp[4..6].copy_from_slice(&2u16.to_be_bytes());
    let mut hmtx = Vec::new();
    push_u16(&mut hmtx, 500);
    push_i16(&mut hmtx, 0);
    push_u16(&mut hmtx, 600);
    push_i16(&mut hmtx, 0);
    let mut sub = Vec::new();
    for v in [4u16, 32, 0, 4, 4, 1, 0, 0x0041, 0xFFFF, 0, 0x0041, 0xFFFF] {
        push_u16(&mut sub, v);
    }
    push_i16(&mut sub, 1 - 0x0041);
    push_i16(&mut sub, 1);
    push_u16(&mut sub, 0);
    push_u16(&mut sub, 0);
    let mut cmap = Vec::new();
    for v in [0u16, 1, 3, 1] {
        push_u16(&mut cmap, v);
    }
    push_u32(&mut cmap, 12);
    cmap.extend_from_slice(&sub);
    let mut tables: Vec<(&[u8; 4], Vec<u8>)> = vec![
        (b"cmap", cmap),
        (b"glyf", glyf),
        (b"head", head),
        (b"hhea", hhea),
        (b"hmtx", hmtx),
        (b"loca", loca),
        (b"maxp", maxp),
    ];
    if include_fvar {
        let mut fvar = vec![0u8; 36];
        fvar[0..2].copy_from_slice(&1u16.to_be_bytes());
        fvar[4..6].copy_from_slice(&16u16.to_be_bytes());
        fvar[6..8].copy_from_slice(&2u16.to_be_bytes());
        fvar[8..10].copy_from_slice(&1u16.to_be_bytes());
        fvar[10..12].copy_from_slice(&20u16.to_be_bytes());
        fvar[16..20].copy_from_slice(b"wght");
        fvar[20..24].copy_from_slice(&(100i32 << 16).to_be_bytes());
        fvar[24..28].copy_from_slice(&(400i32 << 16).to_be_bytes());
        fvar[28..32].copy_from_slice(&(900i32 << 16).to_be_bytes());
        tables.push((b"fvar", fvar));
        tables.sort_by_key(|(tag, _)| *tag);
    }
    let header_len = 12 + tables.len() * 16;
    let mut out = Vec::new();
    push_u32(&mut out, 0x0001_0000);
    push_u16(&mut out, tables.len() as u16);
    push_u16(&mut out, 16);
    push_u16(&mut out, 0);
    push_u16(&mut out, 0);
    let mut body = Vec::new();
    let mut offset = header_len;
    for (tag, data) in &tables {
        out.extend_from_slice(*tag);
        push_u32(&mut out, 0);
        push_u32(&mut out, offset as u32);
        push_u32(&mut out, data.len() as u32);
        body.extend_from_slice(data);
        pad4(&mut body);
        offset = header_len + body.len();
    }
    out.extend_from_slice(&body);
    out
}

#[test]
fn bake_font_fails_closed_on_fvar_and_overlapping_contours_and_passes_static() {
    let dir = temp_dir("cr01");
    let var_ttf = dir.join("var_font.ttf");
    let ov_ttf = dir.join("overlap.ttf");
    std::fs::write(&var_ttf, build_synthetic_ttf(false, true)).unwrap();
    std::fs::write(&ov_ttf, build_synthetic_ttf(true, false)).unwrap();

    let var_out = Command::new(mp_bin())
        .current_dir(&dir)
        .args([
            "bake",
            "font",
            var_ttf.to_str().unwrap(),
            "--out",
            "assets/v",
            "--charset",
            "A",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(var_out.status.code(), Some(2));
    let vj: Value = serde_json::from_slice(&var_out.stdout).unwrap();
    assert_eq!(vj["ok"], false);
    let verr = vj["error"].as_str().unwrap_or("");
    assert!(
        verr.contains("var_font.ttf") && verr.contains("fvar"),
        "{vj}"
    );

    let ov_out = Command::new(mp_bin())
        .current_dir(&dir)
        .args([
            "bake",
            "font",
            ov_ttf.to_str().unwrap(),
            "--out",
            "assets/o",
            "--charset",
            "A",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(ov_out.status.code(), Some(2));
    let oj: Value = serde_json::from_slice(&ov_out.stdout).unwrap();
    assert_eq!(oj["ok"], false);
    let oerr = oj["error"].as_str().unwrap_or("");
    assert!(
        oerr.contains("overlap.ttf") && oerr.contains("'A'") && oerr.contains("U+0041"),
        "{oj}"
    );

    let clean = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/m2_arcade/assets/fonts/Silkscreen-Regular.ttf");
    let ok_out = Command::new(mp_bin())
        .current_dir(&dir)
        .args([
            "bake",
            "font",
            clean.to_str().unwrap(),
            "--out",
            "assets/ok",
            "--size",
            "16",
            "--px-range",
            "2",
            "--charset",
            "AB",
            "--json",
        ])
        .output()
        .unwrap();
    assert_eq!(ok_out.status.code(), Some(0));
    let okj: Value = serde_json::from_slice(&ok_out.stdout).unwrap();
    assert_eq!(okj["ok"], true);

    let _ = std::fs::remove_dir_all(&dir);
}
