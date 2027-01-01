//! Host-only helpers: PNG encoding, asset baking, asset validation and JSON
//! Schema generation.
//!
//! Nothing here may be linked into an Android build. `schemars`, `png`,
//! `image`, `fdsm` and the font parser are deliberately kept out of
//! `mp_schema`/`mp_render_2d` so the shipped `.so` stays small.
//!
//! Primary helpers: [`write_png`], [`scene_schema_value`], [`scene3d_schema_value`],
//! and the asset baking modules ([`bake`], [`bake_mesh`], [`bake_spine`]).
//!
//! See the [MindPalace Wiki](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/wiki) and [`llms.txt`](https://github.com/AhmedAlDiab/MindPalace-The-Open-Game-Engine/blob/main/llms.txt).
#![deny(missing_docs)]

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

pub mod assets;
pub mod atlas_dir;
pub mod atlas_inspect;
pub mod atlas_pack;
pub mod bake;
pub mod bake_mesh;
pub mod bake_spine;
pub mod font_charset;
pub mod font_gate;
pub mod font_inspect;
pub mod fuzz;
pub mod golden_corpus;
pub mod launch_defaults;
pub mod manifest;
pub mod mesh_inspect;
pub mod perceive;
pub mod png_ops;
pub mod scene_patch;
pub mod sha256;
pub mod shots;
pub mod sim_metrics;
pub mod snap_matrix;
pub mod snap_perception;
pub mod snap_query;
pub mod spine_inspect;
pub mod wasm_gzip;

pub use assets::validate_scene_assets;
pub use atlas_dir::bake_atlas_directory;
pub use bake::{
    AtlasBakeOptions, BakeReport, FontBakeOptions, ascii_charset, bake_atlas, bake_font,
};
pub use scene_patch::{apply_patch, set_value, values_equal};

/// Encode tightly packed RGBA8 pixels as a PNG.
pub fn write_png(
    path: impl AsRef<Path>,
    width: u32,
    height: u32,
    rgba: &[u8],
) -> Result<(), String> {
    let expected = width as usize * height as usize * 4;
    if rgba.len() != expected {
        return Err(format!(
            "pixel buffer is {} bytes, expected {expected} for {width}x{height} RGBA8",
            rgba.len()
        ));
    }

    let path = path.as_ref();
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("could not create {}: {error}", parent.display()))?;
    }

    let file = File::create(path)
        .map_err(|error| format!("could not create {}: {error}", path.display()))?;
    let mut encoder = png::Encoder::new(BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .map_err(|error| format!("PNG header failed: {error}"))?;
    writer
        .write_image_data(rgba)
        .map_err(|error| format!("PNG write failed: {error}"))?;
    writer
        .finish()
        .map_err(|error| format!("PNG finish failed: {error}"))?;
    Ok(())
}

/// Statistics used by `mp snap --json` to prove the frame is not blank.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PixelStats {
    /// Total.
    pub total: u64,
    /// Non background.
    pub non_background: u64,
    /// Distinct colours.
    pub distinct_colours: u32,
}

/// Count pixels that differ from `background` and approximate the number of
/// distinct RGB colours (bounded by a small `HashSet` so a 1080x2400 frame is
/// cheap to inspect).
pub fn pixel_stats(rgba: &[u8], background: [u8; 4]) -> PixelStats {
    pixel_stats_within(rgba, background, 0)
}

/// Count pixels that differ from `background` by more than `tolerance` on any
/// RGBA channel, and approximate the number of distinct RGB colours.
pub fn pixel_stats_within(rgba: &[u8], background: [u8; 4], tolerance: u8) -> PixelStats {
    let mut stats = PixelStats {
        total: (rgba.len() / 4) as u64,
        ..PixelStats::default()
    };
    let mut seen = std::collections::HashSet::new();
    for pixel in rgba.as_chunks::<4>().0 {
        let matches_bg = (0..4).all(|i| pixel[i].abs_diff(background[i]) <= tolerance);
        if !matches_bg {
            stats.non_background += 1;
        }
        let key = ((pixel[0] as u32) << 16) | ((pixel[1] as u32) << 8) | pixel[2] as u32;
        if seen.len() < 4096 {
            seen.insert(key);
        }
    }
    stats.distinct_colours = seen.len() as u32;
    stats
}

/// JSON Schema for `Scene`, generated at host build time.
pub fn scene_schema_value() -> serde_json::Value {
    let schema = schemars::schema_for!(mp_schema::Scene);
    serde_json::to_value(schema).expect("schema is serialisable")
}

/// JSON Schema for `Scene3d` (`.scene3d.json`), generated at host build time.
pub fn scene3d_schema_value() -> serde_json::Value {
    let schema = schemars::schema_for!(mp_schema::scene3d::Scene3d);
    serde_json::to_value(schema).expect("3D schema is serialisable")
}

/// Write the scene schema as pretty JSON, creating parent directories.
pub fn write_scene_schema(path: impl AsRef<Path>) -> Result<(), String> {
    let path = path.as_ref();
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("could not create {}: {error}", parent.display()))?;
    }
    let json = serde_json::to_string_pretty(&scene_schema_value())
        .map_err(|error| format!("schema serialisation failed: {error}"))?;
    let mut file = File::create(path)
        .map_err(|error| format!("could not create {}: {error}", path.display()))?;
    file.write_all(json.as_bytes())
        .and_then(|_| file.write_all(b"\n"))
        .map_err(|error| format!("could not write {}: {error}", path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::BufReader;

    #[test]
    fn png_round_trip_is_valid() {
        let dir = std::env::temp_dir().join("mp-tools-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("pixel.png");

        let rgba = vec![255u8; 4 * 2 * 2];
        write_png(&path, 2, 2, &rgba).unwrap();

        let decoder = png::Decoder::new(BufReader::new(File::open(&path).unwrap()));
        let mut reader = decoder.read_info().unwrap();
        let mut buffer = vec![0u8; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buffer).unwrap();
        assert_eq!(info.width, 2);
        assert_eq!(info.height, 2);
        assert_eq!(info.color_type, png::ColorType::Rgba);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stats_detect_non_background_pixels() {
        let mut rgba = vec![0u8; 4 * 3];
        rgba[4..8].copy_from_slice(&[255, 0, 0, 255]);
        let stats = pixel_stats(&rgba, [0, 0, 0, 0]);
        assert_eq!(stats.total, 3);
        assert_eq!(stats.non_background, 1);
        assert_eq!(stats.distinct_colours, 2);
    }

    #[test]
    fn pixel_stats_within_handles_srgb_rounding_and_uniform_non_clear_frame() {
        let clear = [10, 20, 30, 255];
        let rounded_clear = [11, 19, 30, 255, 10, 20, 31, 255];
        let clear_stats = pixel_stats_within(&rounded_clear, clear, 1);
        assert_eq!(clear_stats.total, 2);
        assert_eq!(clear_stats.non_background, 0);

        let solid_non_clear = [200, 10, 10, 255, 200, 10, 10, 255];
        let solid_stats = pixel_stats_within(&solid_non_clear, clear, 1);
        assert_eq!(solid_stats.total, 2);
        assert_eq!(solid_stats.non_background, 2);
        assert_eq!(solid_stats.distinct_colours, 1);
    }

    #[test]
    fn schema_mentions_scene_fields() {
        let schema = scene_schema_value();
        let text = schema.to_string();
        assert!(text.contains("root_entities"));
        assert!(text.contains("ShapeSdf"));
    }
}
