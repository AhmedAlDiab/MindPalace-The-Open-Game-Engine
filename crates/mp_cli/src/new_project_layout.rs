//! Optional `--orientation` and `--canvas` parsing and post-scaffold patching for `mp new`.

use std::path::Path;

use crate::CliError;

/// Validated layout overrides applied after template and genre scaffolding.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LayoutOptions {
    pub orientation: Option<Orientation>,
    pub canvas: Option<(u32, u32)>,
}

/// Supported manifest orientation values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Orientation {
    Portrait,
    Landscape,
}

impl Orientation {
    pub fn parse(raw: &str) -> Result<Self, CliError> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "portrait" => Ok(Self::Portrait),
            "landscape" => Ok(Self::Landscape),
            other => Err(CliError::validation(format!(
                "invalid --orientation `{other}`; expected `portrait` or `landscape`"
            ))),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Portrait => "portrait",
            Self::Landscape => "landscape",
        }
    }
}

/// Parse `<W>x<H>` within `64..=8192` per dimension.
pub fn parse_canvas(raw: &str) -> Result<(u32, u32), CliError> {
    let trimmed = raw.trim();
    let (w_str, h_str) = trimmed
        .split_once('x')
        .or_else(|| trimmed.split_once('X'))
        .ok_or_else(|| {
            CliError::validation(format!(
                "invalid --canvas `{raw}`; expected `<W>x<H>` (e.g. `960x544`)"
            ))
        })?;
    let parse_dim = |part: &str| -> Result<u32, CliError> {
        let value = part.trim().parse::<u32>().map_err(|_| {
            CliError::validation(format!(
                "invalid --canvas `{raw}`; width and height must be integers in 64..=8192"
            ))
        })?;
        if !(64..=8192).contains(&value) {
            return Err(CliError::validation(format!(
                "invalid --canvas `{raw}`; dimensions must be within 64..=8192"
            )));
        }
        Ok(value)
    };
    Ok((parse_dim(w_str)?, parse_dim(h_str)?))
}

/// Apply optional orientation and canvas overrides to `mindpalace.toml` and `scenes/main.scene.json`.
pub fn apply_layout_options(root: &Path, layout: LayoutOptions) -> Result<(), CliError> {
    if let Some(orientation) = layout.orientation {
        let manifest_path = root.join("mindpalace.toml");
        if manifest_path.is_file() {
            let text = std::fs::read_to_string(&manifest_path).map_err(|err| {
                CliError::asset(format!("could not read {}: {err}", manifest_path.display()))
            })?;
            let updated = patch_manifest_orientation(&text, orientation.as_str());
            std::fs::write(&manifest_path, updated).map_err(|err| {
                CliError::asset(format!(
                    "could not write {}: {err}",
                    manifest_path.display()
                ))
            })?;
        }
    }
    if let Some((width, height)) = layout.canvas {
        let scene_path = root.join(crate::manifest::DEFAULT_SCENE);
        if scene_path.is_file() {
            let text = std::fs::read_to_string(&scene_path).map_err(|err| {
                CliError::asset(format!("could not read {}: {err}", scene_path.display()))
            })?;
            let mut value: serde_json::Value = serde_json::from_str(&text).map_err(|err| {
                CliError::validation(format!("invalid {}: {err}", scene_path.display()))
            })?;
            let old_size = value
                .get("canvas")
                .and_then(|c| Some((c.get("width")?.as_f64()?, c.get("height")?.as_f64()?)));
            if let Some(canvas) = value.get_mut("canvas").and_then(|v| v.as_object_mut()) {
                canvas.insert("width".into(), serde_json::json!(width));
                canvas.insert("height".into(), serde_json::json!(height));
            }
            if let Some((old_w, old_h)) = old_size
                && old_w > 0.0
                && old_h > 0.0
                && let Some(entities) = value
                    .get_mut("root_entities")
                    .and_then(|v| v.as_array_mut())
            {
                let (new_w, new_h) = (f64::from(width), f64::from(height));
                let (sx, sy) = (new_w / old_w, new_h / old_h);
                let s_min = sx.min(sy);
                for ent in entities {
                    let Some(comps) = ent.get_mut("components").and_then(|c| c.as_object_mut())
                    else {
                        continue;
                    };
                    let has_camera = comps.contains_key("Camera2D");
                    if let Some(cam) = comps.get_mut("Camera2D").and_then(|c| c.as_object_mut()) {
                        cam.insert("x".into(), serde_json::json!(new_w * 0.5));
                        cam.insert("y".into(), serde_json::json!(new_h * 0.5));
                    }
                    if let Some(tr) = comps.get_mut("Transform").and_then(|c| c.as_object_mut()) {
                        if has_camera {
                            tr.insert("x".into(), serde_json::json!(new_w * 0.5));
                            tr.insert("y".into(), serde_json::json!(new_h * 0.5));
                        } else {
                            if let Some(x) = tr.get("x").and_then(|v| v.as_f64()) {
                                tr.insert(
                                    "x".into(),
                                    serde_json::json!((x * sx).clamp(0.0, new_w)),
                                );
                            }
                            if let Some(y) = tr.get("y").and_then(|v| v.as_f64()) {
                                tr.insert(
                                    "y".into(),
                                    serde_json::json!((y * sy).clamp(0.0, new_h)),
                                );
                            }
                        }
                    }
                    if let Some(shape) = comps.get_mut("ShapeSdf").and_then(|c| c.as_object_mut()) {
                        if let Some(size) = shape.get_mut("size").and_then(|s| s.as_array_mut())
                            && size.len() == 2
                        {
                            if let Some(sw) = size[0].as_f64() {
                                size[0] = serde_json::json!(sw * sx);
                            }
                            if let Some(sh) = size[1].as_f64() {
                                size[1] = serde_json::json!(sh * sy);
                            }
                        }
                        if let Some(r) = shape.get("corner_radius").and_then(|v| v.as_f64()) {
                            shape.insert("corner_radius".into(), serde_json::json!(r * s_min));
                        }
                    }
                }
            }
            let rendered = serde_json::to_string_pretty(&value)
                .map_err(|err| CliError::validation(err.to_string()))?;
            std::fs::write(&scene_path, format!("{rendered}\n")).map_err(|err| {
                CliError::asset(format!("could not write {}: {err}", scene_path.display()))
            })?;
        }
    }
    Ok(())
}

fn patch_manifest_orientation(text: &str, orientation: &str) -> String {
    let mut out = Vec::new();
    let mut in_game = false;
    let mut replaced = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') && trimmed.ends_with(']') {
            if in_game && !replaced {
                out.push(format!("orientation = \"{orientation}\""));
                replaced = true;
            }
            in_game = trimmed == "[game]";
            out.push(line.to_owned());
            continue;
        }
        if in_game && trimmed.starts_with("orientation") && trimmed.contains('=') {
            out.push(format!("orientation = \"{orientation}\""));
            replaced = true;
            continue;
        }
        out.push(line.to_owned());
    }
    if in_game && !replaced {
        out.push(format!("orientation = \"{orientation}\""));
        replaced = true;
    }
    if !replaced {
        out.push(String::new());
        out.push("[game]".to_owned());
        out.push(format!("orientation = \"{orientation}\""));
    }
    format!("{}\n", out.join("\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_orientation_and_canvas_bounds() {
        assert_eq!(
            Orientation::parse("landscape").unwrap(),
            Orientation::Landscape
        );
        assert_eq!(
            Orientation::parse("PORTRAIT").unwrap(),
            Orientation::Portrait
        );
        assert!(Orientation::parse("diagonal").is_err());

        assert_eq!(parse_canvas("960x544").unwrap(), (960, 544));
        assert_eq!(parse_canvas("1280X720").unwrap(), (1280, 720));
        assert!(parse_canvas("63x720").is_err());
        assert!(parse_canvas("8193x720").is_err());
        assert!(parse_canvas("1280").is_err());
    }

    #[test]
    fn patches_manifest_orientation_idempotently() {
        let base = "[project]\nname = \"demo\"\n\n[game]\norientation = \"portrait\"\n";
        let updated = patch_manifest_orientation(base, "landscape");
        assert!(updated.contains("orientation = \"landscape\""));
        assert!(!updated.contains("orientation = \"portrait\""));

        let no_game = "[project]\nname = \"demo\"\n";
        let added = patch_manifest_orientation(no_game, "landscape");
        assert!(added.contains("[game]\norientation = \"landscape\""));
    }
}
