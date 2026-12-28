//! Synthetic TrueType binary tests for `font_gate::check_font_source` (`CR-01`).

use std::path::Path;

use fdsm_ttf_parser::ttf_parser::Face;

use super::check_font_source;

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
    // Glyph 1 ('A'): either a clean rectangle or a self-crossing bowtie contour.
    let (pts, x_max, y_max): (&[(i16, i16)], i16, i16) = if overlapping {
        (&[(0, 0), (500, 500), (0, 500), (500, 0)], 500, 500)
    } else {
        (&[(0, 0), (0, 500), (500, 500), (500, 0)], 500, 500)
    };
    let mut glyf = Vec::new();
    push_i16(&mut glyf, 1); // numberOfContours
    push_i16(&mut glyf, 0); // xMin
    push_i16(&mut glyf, 0); // yMin
    push_i16(&mut glyf, x_max);
    push_i16(&mut glyf, y_max);
    push_u16(&mut glyf, (pts.len() - 1) as u16); // endPtsOfContours[0]
    push_u16(&mut glyf, 0); // instructionLength
    glyf.extend(std::iter::repeat_n(0x01u8, pts.len())); // on-curve, 2-byte signed deltas
    let mut prev_x = 0i16;
    for &(x, _) in pts {
        push_i16(&mut glyf, x - prev_x);
        prev_x = x;
    }
    let mut prev_y = 0i16;
    for &(_, y) in pts {
        push_i16(&mut glyf, y - prev_y);
        prev_y = y;
    }
    pad4(&mut glyf);

    // loca (short format, numGlyphs = 2: g0 empty, g1 at offset 0..glyf.len()).
    let mut loca = Vec::new();
    push_u16(&mut loca, 0);
    push_u16(&mut loca, 0);
    push_u16(&mut loca, (glyf.len() / 2) as u16);

    // head (54 bytes).
    let mut head = vec![0u8; 54];
    head[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    head[12..16].copy_from_slice(&0x5F0F_3CF5u32.to_be_bytes());
    head[18..20].copy_from_slice(&1000u16.to_be_bytes()); // unitsPerEm
    head[36..38].copy_from_slice(&0i16.to_be_bytes());
    head[38..40].copy_from_slice(&0i16.to_be_bytes());
    head[40..42].copy_from_slice(&500i16.to_be_bytes());
    head[42..44].copy_from_slice(&500i16.to_be_bytes());
    // indexToLocFormat = 0 (short) at offset 50.

    // hhea (36 bytes).
    let mut hhea = vec![0u8; 36];
    hhea[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    hhea[4..6].copy_from_slice(&800i16.to_be_bytes()); // ascender
    hhea[6..8].copy_from_slice(&(-200i16).to_be_bytes()); // descender
    hhea[10..12].copy_from_slice(&600u16.to_be_bytes()); // advanceWidthMax
    hhea[34..36].copy_from_slice(&2u16.to_be_bytes()); // numberOfHMetrics

    // maxp (6 bytes version 0.5 or 32 bytes version 1.0).
    let mut maxp = vec![0u8; 32];
    maxp[0..4].copy_from_slice(&0x0001_0000u32.to_be_bytes());
    maxp[4..6].copy_from_slice(&2u16.to_be_bytes()); // numGlyphs

    // hmtx (2 entries).
    let mut hmtx = Vec::new();
    push_u16(&mut hmtx, 500);
    push_i16(&mut hmtx, 0);
    push_u16(&mut hmtx, 600);
    push_i16(&mut hmtx, 0);

    // cmap format 4 mapping 'A' (0x0041) -> glyph 1.
    let mut sub = Vec::new();
    push_u16(&mut sub, 4); // format
    push_u16(&mut sub, 32); // length
    push_u16(&mut sub, 0); // language
    push_u16(&mut sub, 4); // segCountX2 (2 segments)
    push_u16(&mut sub, 4); // searchRange
    push_u16(&mut sub, 1); // entrySelector
    push_u16(&mut sub, 0); // rangeShift
    push_u16(&mut sub, 0x0041); // endCode[0]
    push_u16(&mut sub, 0xFFFF); // endCode[1]
    push_u16(&mut sub, 0); // reservedPad
    push_u16(&mut sub, 0x0041); // startCode[0]
    push_u16(&mut sub, 0xFFFF); // startCode[1]
    push_i16(&mut sub, 1 - 0x0041); // idDelta[0]
    push_i16(&mut sub, 1); // idDelta[1]
    push_u16(&mut sub, 0); // idRangeOffset[0]
    push_u16(&mut sub, 0); // idRangeOffset[1]
    let mut cmap = Vec::new();
    push_u16(&mut cmap, 0); // version
    push_u16(&mut cmap, 1); // numTables
    push_u16(&mut cmap, 3); // platformID (Windows)
    push_u16(&mut cmap, 1); // encodingID (Unicode BMP)
    push_u32(&mut cmap, 12); // offset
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
        // fvar header (16 B) + 1 VariationAxisRecord (20 B) so Face::is_variable() is true.
        let mut fvar = vec![0u8; 36];
        fvar[0..2].copy_from_slice(&1u16.to_be_bytes()); // majorVersion
        fvar[4..6].copy_from_slice(&16u16.to_be_bytes()); // axesArrayOffset
        fvar[6..8].copy_from_slice(&2u16.to_be_bytes()); // reserved
        fvar[8..10].copy_from_slice(&1u16.to_be_bytes()); // axisCount
        fvar[10..12].copy_from_slice(&20u16.to_be_bytes()); // axisSize
        fvar[16..20].copy_from_slice(b"wght");
        fvar[20..24].copy_from_slice(&(100i32 << 16).to_be_bytes());
        fvar[24..28].copy_from_slice(&(400i32 << 16).to_be_bytes());
        fvar[28..32].copy_from_slice(&(900i32 << 16).to_be_bytes());
        tables.push((b"fvar", fvar));
        tables.sort_by_key(|(tag, _)| *tag);
    }

    let num_tables = tables.len() as u16;
    let header_len = 12 + (num_tables as usize) * 16;
    let mut out = Vec::new();
    push_u32(&mut out, 0x0001_0000);
    push_u16(&mut out, num_tables);
    push_u16(&mut out, 16);
    push_u16(&mut out, 0);
    push_u16(&mut out, 0);

    let mut body = Vec::new();
    let mut offset = header_len;
    for (tag, data) in &tables {
        out.extend_from_slice(*tag);
        push_u32(&mut out, 0); // checksum (not checked by ttf_parser)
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
fn clean_static_ttf_passes_gate() {
    let data = build_synthetic_ttf(false, false);
    let face = Face::parse(&data, 0).expect("valid synthetic TTF");
    assert!(check_font_source(Path::new("clean.ttf"), &face, &['A']).is_ok());
}

#[test]
fn fvar_variable_ttf_fails_closed_with_path_and_fvar() {
    let data = build_synthetic_ttf(false, true);
    let face = Face::parse(&data, 0).expect("valid synthetic variable TTF");
    let err = check_font_source(Path::new("var_font.ttf"), &face, &['A']).unwrap_err();
    assert!(err.contains("var_font.ttf"), "{err}");
    assert!(err.contains("fvar"), "{err}");
}

#[test]
fn self_overlapping_contour_fails_closed_naming_glyph_and_codepoint() {
    let data = build_synthetic_ttf(true, false);
    let face = Face::parse(&data, 0).expect("valid synthetic overlapping TTF");
    let err = check_font_source(Path::new("overlap.ttf"), &face, &['A']).unwrap_err();
    assert!(err.contains("overlap.ttf"), "{err}");
    assert!(err.contains("'A'"), "{err}");
    assert!(err.contains("U+0041"), "{err}");
}
