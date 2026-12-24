//! Adaptive launcher icon generation for `mp build android`.
//!
//! Host-only (never linked into Android): validates the configured PNGs
//! (hand-rolled IHDR parsing, no image crate) and syncs adaptive-icon
//! resources into the project's `android/app/src/main/res/`. Unconfigured
//! projects keep the pre-seeded defaults that ship in the template, so a
//! standalone `gradlew assembleRelease` always compiles.

use std::path::{Path, PathBuf};

use crate::CliError;

/// Parsed PNG header facts needed for icon validation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PngInfo {
    pub width: u32,
    pub height: u32,
}

/// Background flavour resolved from `icon_background`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum IconBackground<'a> {
    /// `#RRGGBB` hex colour.
    Color(u8, u8, u8),
    /// Project-relative PNG path.
    Png(&'a str),
}

const PNG_SIGNATURE: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];

fn read_png_info(bytes: &[u8], path: &Path) -> Result<PngInfo, CliError> {
    if bytes.len() < 24 || bytes[0..8] != PNG_SIGNATURE {
        return Err(CliError::validation(format!(
            "icon file {path} is not a PNG",
            path = path.display()
        )));
    }
    if &bytes[12..16] != b"IHDR" {
        return Err(CliError::validation(format!(
            "icon file {} has no IHDR chunk",
            path.display()
        )));
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    Ok(PngInfo { width, height })
}

fn read_icon(root: &Path, relative: &str, role: &str) -> Result<(PathBuf, PngInfo), CliError> {
    let contained = mp_platform::assets::resolve_within(root, Path::new(""), relative)
        .map_err(|error| CliError::validation(format!("{role} icon: {error}")))?;
    let path = root.join(contained);
    let bytes = std::fs::read(&path).map_err(|error| {
        CliError::asset(format!(
            "{role} icon `{relative}` not found under {}: {error}",
            root.display()
        ))
    })?;
    let info = read_png_info(&bytes, &path)?;
    if info.width < 48 || info.height < 48 {
        return Err(CliError::validation(format!(
            "{role} icon `{relative}` is {}x{}; adaptive icons need at least 48x48 (512x512 recommended for Play)",
            info.width, info.height
        )));
    }
    Ok((path, info))
}

/// Parse `icon_background`: `#RRGGBB` or a relative PNG path.
pub fn parse_icon_background(value: &str) -> Result<IconBackground<'_>, CliError> {
    if let Some(hex) = value.strip_prefix('#') {
        if hex.len() != 6 || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(CliError::validation(format!(
                "android.icon_background `{value}` is not #RRGGBB"
            )));
        }
        let parse = |at: usize| {
            u8::from_str_radix(&hex[at..at + 2], 16).map_err(|_| {
                CliError::validation(format!("android.icon_background `{value}` is not #RRGGBB"))
            })
        };
        return Ok(IconBackground::Color(parse(0)?, parse(2)?, parse(4)?));
    }
    if value.ends_with(".png") {
        return Ok(IconBackground::Png(value));
    }
    Err(CliError::validation(format!(
        "android.icon_background `{value}` must be #RRGGBB or a .png path"
    )))
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), CliError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|error| {
            CliError::asset(format!("could not create {}: {error}", parent.display()))
        })?;
    }
    std::fs::write(path, bytes)
        .map_err(|error| CliError::asset(format!("could not write {}: {error}", path.display())))
}

fn remove_if_present(path: &Path) {
    let _ = std::fs::remove_file(path);
}

fn adaptive_template(background_ref: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<adaptive-icon xmlns:android=\"http://schemas.android.com/apk/res/android\">\n    <background android:drawable=\"{background_ref}\" />\n    <foreground android:drawable=\"@drawable/ic_launcher_foreground\" />\n</adaptive-icon>\n"
    )
}

fn background_xml(r: u8, g: u8, b: u8) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<resources>\n    <color name=\"ic_launcher_background\">#{r:02X}{g:02X}{b:02X}</color>\n</resources>\n"
    )
}

/// Sync icon resources for a project. `foreground`/`background` are the raw
/// `mindpalace.toml` strings; when both are `None` nothing is written (the
/// pre-seeded template defaults stay in place).
pub fn sync_icons(
    res_dir: &Path,
    project_root: &Path,
    foreground: Option<&str>,
    background: Option<&str>,
) -> Result<(), CliError> {
    if foreground.is_none() && background.is_none() {
        return Ok(());
    }
    let values_dir = res_dir.join("values");
    if let Some(raw) = background {
        match parse_icon_background(raw)? {
            IconBackground::Color(r, g, b) => {
                write_file(
                    &values_dir.join("ic_launcher_background.xml"),
                    background_xml(r, g, b).as_bytes(),
                )?;
                // Stale opposite resource must go (guardrail #1).
                remove_if_present(&res_dir.join("drawable/ic_launcher_background.png"));
            }
            IconBackground::Png(relative) => {
                let (path, _info) = read_icon(project_root, relative, "background")?;
                let bytes = std::fs::read(&path).map_err(|error| {
                    CliError::asset(format!("could not read {}: {error}", path.display()))
                })?;
                write_file(&res_dir.join("drawable/ic_launcher_background.png"), &bytes)?;
                remove_if_present(&values_dir.join("ic_launcher_background.xml"));
            }
        }
    }
    if let Some(relative) = foreground {
        let (path, info) = read_icon(project_root, relative, "foreground")?;
        let bytes = std::fs::read(&path).map_err(|error| {
            CliError::asset(format!("could not read {}: {error}", path.display()))
        })?;
        write_file(&res_dir.join("drawable/ic_launcher_foreground.png"), &bytes)?;
        // Legacy launcher icon: same bitmap (Play downscales as needed).
        write_file(&res_dir.join("mipmap-xxhdpi/ic_launcher.png"), &bytes)?;
        write_file(&res_dir.join("mipmap-xxhdpi/ic_launcher_round.png"), &bytes)?;
        let _ = info;
    }
    let background_ref = if matches!(
        background.map(parse_icon_background).transpose()?,
        Some(IconBackground::Png(_))
    ) {
        "@drawable/ic_launcher_background"
    } else {
        // A previous PNG configuration removed the color referenced below.
        let color = values_dir.join("ic_launcher_background.xml");
        if background.is_none() && !color.exists() {
            write_file(
                &color,
                include_bytes!(
                    "../templates/android/app/src/main/res/values/ic_launcher_background.xml"
                ),
            )?;
        }
        remove_if_present(&res_dir.join("drawable/ic_launcher_background.png"));
        "@color/ic_launcher_background"
    };
    let anydpi = res_dir.join("mipmap-anydpi-v26");
    let adaptive = adaptive_template(background_ref);
    write_file(&anydpi.join("ic_launcher.xml"), adaptive.as_bytes())?;
    write_file(&anydpi.join("ic_launcher_round.xml"), adaptive.as_bytes())?;
    Ok(())
}

/// Validate configured icon fields without writing (used by `mp validate`-style
/// checks and unit tests). Existence is checked against `root`.
pub fn validate_icons(
    root: &Path,
    foreground: Option<&str>,
    background: Option<&str>,
) -> Result<(), CliError> {
    if let Some(relative) = foreground {
        read_icon(root, relative, "foreground")?;
    }
    if let Some(raw) = background {
        match parse_icon_background(raw)? {
            IconBackground::Color(..) => {}
            IconBackground::Png(relative) => {
                read_icon(root, relative, "background")?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_bytes(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(33);
        bytes.extend_from_slice(&PNG_SIGNATURE);
        bytes.extend_from_slice(&13u32.to_be_bytes());
        bytes.extend_from_slice(b"IHDR");
        bytes.extend_from_slice(&width.to_be_bytes());
        bytes.extend_from_slice(&height.to_be_bytes());
        bytes.extend_from_slice(&[8, 6, 0, 0, 0, 0, 0, 0, 0]);
        bytes
    }

    #[test]
    fn png_info_parses_and_rejects_non_png() {
        let info = match read_png_info(&png_bytes(512, 512), Path::new("icon.png")) {
            Ok(info) => info,
            Err(error) => panic!("png parse failed: {}", error.message),
        };
        assert_eq!(
            info,
            PngInfo {
                width: 512,
                height: 512
            }
        );
        assert!(read_png_info(b"not a png at all........", Path::new("x.png")).is_err());
    }

    #[test]
    fn background_parsing_accepts_hex_and_png_only() {
        assert!(matches!(
            parse_icon_background("#1B1E28"),
            Ok(IconBackground::Color(0x1B, 0x1E, 0x28))
        ));
        assert!(matches!(
            parse_icon_background("assets/bg.png"),
            Ok(IconBackground::Png("assets/bg.png"))
        ));
        assert!(parse_icon_background("#12").is_err());
        assert!(parse_icon_background("bg.jpg").is_err());
        assert!(parse_icon_background("#GGGGGG").is_err());
        assert!(parse_icon_background("#aé€").is_err());
        assert!(parse_icon_background("#ＡＢ").is_err());
    }

    #[test]
    fn sync_swaps_background_resources_without_stale_leftovers() {
        let dir = std::env::temp_dir().join(format!("mp-icons-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let project = dir.join("proj");
        let res = project.join("res");
        std::fs::create_dir_all(project.join("assets")).unwrap();
        std::fs::write(project.join("assets/fg.png"), png_bytes(512, 512)).unwrap();
        std::fs::write(project.join("assets/bg.png"), png_bytes(512, 512)).unwrap();

        match sync_icons(&res, &project, Some("assets/fg.png"), Some("#102030")) {
            Ok(()) => {}
            Err(error) => panic!("sync_icons hex background failed: {}", error.message),
        }
        assert!(res.join("values/ic_launcher_background.xml").is_file());
        assert!(!res.join("drawable/ic_launcher_background.png").exists());
        assert!(res.join("mipmap-anydpi-v26/ic_launcher.xml").is_file());
        assert!(res.join("mipmap-xxhdpi/ic_launcher.png").is_file());

        match sync_icons(&res, &project, Some("assets/fg.png"), Some("assets/bg.png")) {
            Ok(()) => {}
            Err(error) => panic!("sync_icons png background failed: {}", error.message),
        }
        assert!(res.join("drawable/ic_launcher_background.png").is_file());
        assert!(!res.join("values/ic_launcher_background.xml").exists());
        sync_icons(&res, &project, Some("assets/fg.png"), None).unwrap();
        assert!(!res.join("drawable/ic_launcher_background.png").exists());
        assert!(res.join("values/ic_launcher_background.xml").is_file());
        for file in ["ic_launcher.xml", "ic_launcher_round.xml"] {
            let xml = std::fs::read_to_string(res.join("mipmap-anydpi-v26").join(file)).unwrap();
            assert!(xml.contains("@color/ic_launcher_background"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
