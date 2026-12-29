//! Semantic validation for [`crate::Tilemap`].

use std::collections::BTreeSet;

use super::{ValidationReport, check_color, check_finite};
use crate::{MAX_TILEMAP_CELLS, MAX_TILEMAP_DIM, Tilemap};

fn is_printable_ascii(byte: u8) -> bool {
    (0x20..=0x7E).contains(&byte)
}

pub(super) fn validate_tilemap(
    file: &str,
    base: &str,
    tm: &Tilemap,
    report: &mut ValidationReport,
) {
    for (idx, val) in tm.tile_size.into_iter().enumerate() {
        let path = format!("{base}.tile_size.{idx}");
        check_finite(file, &path, val, report);
        if val.is_finite() && (val <= 0.0 || val > 16_384.0) {
            report.error(
                file,
                path,
                "INVALID_TILE_SIZE",
                format!("tile_size[{idx}] {val} must be in (0, 16384]"),
            );
        }
    }
    check_finite(file, &format!("{base}.z_layer"), tm.z_layer, report);

    let has_atlas = match tm.atlas.as_deref() {
        Some(atlas) if atlas.trim().is_empty() => {
            report.error(
                file,
                format!("{base}.atlas"),
                "EMPTY_ASSET_PATH",
                "tilemap atlas path must not be empty when present",
            );
            false
        }
        Some(atlas) if !super::is_safe_2d_asset(atlas) => {
            report.error(
                file,
                format!("{base}.atlas"),
                "UNSAFE_PATH",
                "tilemap atlas path must be a safe relative path",
            );
            true
        }
        Some(_) => true,
        None => false,
    };

    let mut known_bytes = [false; 128];
    for (key, def) in &tm.legend {
        let key_path = format!("{base}.legend.{key}");
        let bytes = key.as_bytes();
        if bytes.len() != 1 || !is_printable_ascii(bytes[0]) {
            report.error(
                file,
                key_path,
                "INVALID_TILE_KEY",
                format!("tilemap legend key `{key}` must be a single printable ASCII character"),
            );
            continue;
        }
        if bytes[0] == b' ' || bytes[0] == b'.' {
            report.error(
                file,
                key_path,
                "RESERVED_TILE_KEY",
                format!("tilemap legend key `{key}` is reserved for implicit empty cells"),
            );
            continue;
        }
        known_bytes[bytes[0] as usize] = true;
        if let Some(frame) = &def.frame {
            if frame.trim().is_empty() {
                report.error(
                    file,
                    format!("{key_path}.frame"),
                    "EMPTY_FRAME",
                    "tilemap frame name must not be empty when present",
                );
            } else if !has_atlas {
                report.error(
                    file,
                    format!("{key_path}.frame"),
                    "MISSING_TILEMAP_ATLAS",
                    format!("tile `{key}` references frame `{frame}` but Tilemap.atlas is missing"),
                );
            }
        }
        if let Some(color) = &def.color {
            check_color(file, &format!("{key_path}.color"), color, report);
        }
    }

    if tm.rows.is_empty() || tm.rows.len() > MAX_TILEMAP_DIM {
        report.error(
            file,
            format!("{base}.rows"),
            "INVALID_TILEMAP",
            format!(
                "tilemap row count {} must be in 1..={MAX_TILEMAP_DIM}",
                tm.rows.len()
            ),
        );
        return;
    }

    let mut total_cells = 0usize;
    let mut bad_chars = BTreeSet::new();
    for (r, row) in tm.rows.iter().enumerate() {
        let row_path = format!("{base}.rows[{r}]");
        if row.is_empty() || row.len() > MAX_TILEMAP_DIM {
            report.error(
                file,
                row_path,
                "INVALID_TILEMAP",
                format!(
                    "tilemap row {r} length {} must be in 1..={MAX_TILEMAP_DIM}",
                    row.len()
                ),
            );
            continue;
        }
        total_cells = total_cells.saturating_add(row.len());
        for (c, &b) in row.as_bytes().iter().enumerate() {
            if !is_printable_ascii(b) {
                report.error(
                    file,
                    row_path.clone(),
                    "INVALID_TILEMAP",
                    format!("row {r} column {c} contains non-printable ASCII byte {b}"),
                );
                break;
            }
            let ch = b as char;
            if !known_bytes[b as usize] && b != b' ' && b != b'.' && bad_chars.insert(ch) {
                report.error(
                    file,
                    row_path.clone(),
                    "UNKNOWN_TILE_CHAR",
                    format!(
                        "tile character `{ch}` is not defined in legend (and is not `' '` or `'.'`)"
                    ),
                );
            }
        }
    }
    if total_cells > MAX_TILEMAP_CELLS {
        report.error(
            file,
            format!("{base}.rows"),
            "INVALID_TILEMAP",
            format!("tilemap has {total_cells} cells, exceeding limit of {MAX_TILEMAP_CELLS}"),
        );
    }
}
