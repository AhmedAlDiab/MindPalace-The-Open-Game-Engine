//! `mp bake atlas <dir>`: pack a PNG directory into one atlas.
//!
//! Host-only. PNG decoding lives in `bake`/`image`; this module only decides
//! trim rectangles, cell sizes and placements, then composites the sheet.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use mp_schema::assets::{AtlasFrame, AtlasMeta};

use crate::atlas_pack::{PackRect, pack};
use crate::bake::{AtlasBakeOptions, BakeReport, output_paths, write_json, write_parent};

struct Sprite {
    name: String,
    source_w: u32,
    source_h: u32,
    trim_x: u32,
    trim_y: u32,
    w: u32,
    h: u32,
    pixels: Vec<u8>,
    trimmed: bool,
}

/// Bake every `.png` under `input_dir` into one packed atlas.
///
/// Frame names are the relative paths (separators normalized to `/`) with the
/// extension removed, sorted by name. Sprites are optionally trimmed, extruded
/// so bilinear sampling never bleeds a neighbour, then packed deterministically.
pub fn bake_atlas_directory(
    input_dir: impl AsRef<Path>,
    out_prefix: impl AsRef<Path>,
    options: &AtlasBakeOptions,
) -> Result<BakeReport, String> {
    let input_dir = input_dir.as_ref();
    let out_prefix = out_prefix.as_ref();
    if options.max_size == 0 || options.max_size > 16_384 {
        return Err(format!(
            "--max-size {} is outside 1..=16384",
            options.max_size
        ));
    }

    let border = options
        .padding
        .checked_add(options.extrude)
        .and_then(|v| v.checked_mul(2))
        .filter(|&v| v < options.max_size)
        .ok_or("padding and extrusion leave no room for a sprite")?;
    let mut sources = Vec::new();
    collect_pngs(input_dir, input_dir, &mut sources)?;
    if sources.is_empty() {
        return Err(format!("no .png files found under {}", input_dir.display()));
    }
    sources.sort_by(|a, b| a.0.cmp(&b.0));
    for pair in sources.windows(2) {
        if pair[0].0 == pair[1].0 {
            return Err(format!("duplicate frame name `{}`", pair[0].0));
        }
    }

    let mut sprites = Vec::with_capacity(sources.len());
    let mut rects: Vec<PackRect> = Vec::with_capacity(sources.len());
    let mut trimmed_count = 0;
    for (name, path) in &sources {
        let decoded = image::open(path)
            .map_err(|error| format!("could not decode {}: {error}", path.display()))?
            .into_rgba8();
        let (source_w, source_h, pixels) = crate::bake::scale_rgba_nearest(
            decoded.width(),
            decoded.height(),
            decoded.into_raw(),
            options.scale,
        )?;
        let (x, y, w, h) = if options.trim {
            trim_bounds(&pixels, source_w, source_h)
        } else {
            (0, 0, source_w, source_h)
        };
        let trimmed = (x, y, w, h) != (0, 0, source_w, source_h);
        if trimmed {
            trimmed_count += 1;
        }
        if w.max(h) > options.max_size - border {
            let hint = if options.max_size <= 2048 {
                " (retry with --max-size 4096)"
            } else {
                ""
            };
            return Err(format!(
                "{name} exceeds atlas size including padding and extrusion{hint}"
            ));
        }
        let stride = source_w as usize;
        let mut crop = Vec::with_capacity(w as usize * h as usize * 4);
        for row in 0..h as usize {
            let start = ((y as usize + row) * stride + x as usize) * 4;
            crop.extend_from_slice(&pixels[start..start + w as usize * 4]);
        }

        rects.push(PackRect {
            name: name.clone(),
            w: w + border,
            h: h + border,
        });
        sprites.push(Sprite {
            name: name.clone(),
            source_w,
            source_h,
            trim_x: x,
            trim_y: y,
            w,
            h,
            pixels: crop,
            trimmed,
        });
    }

    let (atlas_w, atlas_h, placements) =
        pack(&rects, options.max_size, options.pot).map_err(|err| {
            if options.max_size <= 2048 {
                format!("{err} (retry with --max-size 4096)")
            } else {
                err
            }
        })?;

    let mut rgba = vec![0u8; atlas_w as usize * atlas_h as usize * 4];
    let mut frames = BTreeMap::new();
    for placed in &placements {
        let sprite = sprites
            .iter()
            .find(|sprite| sprite.name == placed.name)
            .ok_or_else(|| format!("internal: placed sprite `{}` is missing", placed.name))?;
        let origin_x = placed.x + options.padding;
        let origin_y = placed.y + options.padding;
        let span_w = sprite.w + options.extrude * 2;
        let span_h = sprite.h + options.extrude * 2;
        for dy in 0..span_h {
            let sy = (i64::from(dy) - i64::from(options.extrude)).clamp(0, i64::from(sprite.h) - 1)
                as u32;
            for dx in 0..span_w {
                let sx = (i64::from(dx) - i64::from(options.extrude))
                    .clamp(0, i64::from(sprite.w) - 1) as u32;
                // Pixel indices are computed in `usize`: a 4096x4096 atlas is
                // 67,108,864 bytes and larger sheets overflow `u32` arithmetic
                // before they overflow the allocation.
                let dest =
                    ((origin_y + dy) as usize * atlas_w as usize + (origin_x + dx) as usize) * 4;
                let src = (sy as usize * sprite.w as usize + sx as usize) * 4;
                rgba[dest..dest + 4].copy_from_slice(&sprite.pixels[src..src + 4]);
            }
        }
        let mut frame = AtlasFrame::new(
            origin_x + options.extrude,
            origin_y + options.extrude,
            sprite.w,
            sprite.h,
        );
        if sprite.trimmed {
            frame.source_w = Some(sprite.source_w);
            frame.source_h = Some(sprite.source_h);
            frame.trim_x = Some(sprite.trim_x);
            frame.trim_y = Some(sprite.trim_y);
        }
        frames.insert(sprite.name.clone(), frame);
    }

    let packed_area: u64 = sprites
        .iter()
        .map(|sprite| u64::from(sprite.w) * u64::from(sprite.h))
        .sum();
    let occupancy = packed_area as f32 / (u64::from(atlas_w) * u64::from(atlas_h)) as f32;

    let (json_path, raw_path, _png_path) = output_paths(out_prefix, "atlas");
    write_parent(&raw_path)?;
    std::fs::write(&raw_path, &rgba)
        .map_err(|error| format!("could not write {}: {error}", raw_path.display()))?;
    if let Some(preview_path) = options.preview_png.as_ref() {
        write_parent(preview_path)?;
        crate::write_png(preview_path, atlas_w, atlas_h, &rgba)
            .map_err(|error| format!("could not write {}: {error}", preview_path.display()))?;
    }

    let meta = AtlasMeta {
        version: 1,
        image: raw_path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("atlas.rgba")
            .to_owned(),
        width: atlas_w,
        height: atlas_h,
        filter: options.filter,
        frames,
    };
    write_json(&json_path, &meta)?;
    let frame_count = meta.frames.len();

    Ok(BakeReport {
        json_path: Some(json_path.clone()),
        rgba_path: Some(raw_path.clone()),
        files: vec![raw_path, json_path],
        width: atlas_w,
        height: atlas_h,
        frame_count,
        occupancy,
        trimmed: trimmed_count,
        padding: options.padding,
        ..BakeReport::default()
    })
}

/// Collect `(frame name, path)` for every PNG below `dir`.
fn collect_pngs(root: &Path, dir: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
    const MAX_DEPTH: usize = 64;
    let canonical = |p: &Path| {
        p.canonicalize()
            .map_err(|e| format!("could not resolve {}: {e}", p.display()))
    };
    let base = canonical(root)?;
    let mut visited = std::collections::HashSet::new();
    let mut stack = vec![(dir.to_owned(), 0)];
    while let Some((path, depth)) = stack.pop() {
        let resolved = canonical(&path)?;
        if !resolved.starts_with(&base) {
            return Err(format!("{} is outside {}", path.display(), root.display()));
        }
        if resolved.is_dir() {
            if !visited.insert(resolved) {
                continue;
            }
            if depth > MAX_DEPTH {
                return Err(format!(
                    "atlas directory depth exceeds {MAX_DEPTH}: {}",
                    path.display()
                ));
            }
            let failure = |e| format!("could not read {}: {e}", path.display());
            let mut children = std::fs::read_dir(&path)
                .map_err(failure)?
                .map(|entry| entry.map(|e| e.path()))
                .collect::<Result<Vec<_>, _>>()
                .map_err(failure)?;
            children.sort();
            stack.extend(children.into_iter().rev().map(|child| (child, depth + 1)));
            continue;
        }
        let is_png = path
            .extension()
            .and_then(|ext| ext.to_str())
            .is_some_and(|ext| ext.eq_ignore_ascii_case("png"));
        if !is_png {
            continue;
        }
        let relative = path
            .strip_prefix(root)
            .map_err(|_| format!("{} is outside {}", path.display(), root.display()))?;
        let text = relative
            .to_str()
            .ok_or_else(|| format!("frame path is not UTF-8: {}", relative.display()))?;
        let normalized = text.replace('\\', "/");
        out.push((normalized[..normalized.len() - 4].to_owned(), path));
    }
    Ok(())
}

/// Bounding box of pixels with non-zero alpha; a fully transparent image keeps
/// a `1x1` rect so packing never sees a zero-sized cell.
fn trim_bounds(pixels: &[u8], width: u32, height: u32) -> (u32, u32, u32, u32) {
    let mut min_x = width;
    let mut min_y = height;
    let mut max_x = 0;
    let mut max_y = 0;
    let mut found = false;
    for y in 0..height {
        for x in 0..width {
            if pixels[((y * width + x) * 4 + 3) as usize] == 0 {
                continue;
            }
            found = true;
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    }
    if !found {
        return (0, 0, 1, 1);
    }
    (min_x, min_y, max_x - min_x + 1, max_y - min_y + 1)
}

#[cfg(test)]
#[path = "atlas_dir_tests.rs"]
mod tests;
