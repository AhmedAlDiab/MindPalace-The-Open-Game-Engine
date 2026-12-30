use super::*;

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mp-val-proj-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(dir.join("scenes")).unwrap();
    fs::create_dir_all(dir.join("assets/fonts")).unwrap();
    fs::write(dir.join("mindpalace.toml"), "[project]\nname = \"vp\"\n").unwrap();
    dir
}

fn write_minimal_font(dir: &Path, chars: &[char]) {
    let mut glyphs = String::new();
    for (i, ch) in chars.iter().enumerate() {
        if i > 0 {
            glyphs.push(',');
        }
        glyphs.push_str(&format!(
            "\"{}\":{{\"x\":0,\"y\":0,\"w\":8,\"h\":8,\"offset_x\":0,\"offset_y\":8,\"advance\":8}}",
            ch
        ));
    }
    let meta = format!(
        "{{\"image\":\"ui.msdf.rgba\",\"width\":4,\"height\":4,\"size\":32.0,\"px_range\":4.0,\"line_height\":32.0,\"glyphs\":{{{glyphs}}}}}"
    );
    fs::write(dir.join("assets/fonts/ui.msdf.json"), meta).unwrap();
    fs::write(dir.join("assets/fonts/ui.msdf.rgba"), vec![0u8; 4 * 4 * 4]).unwrap();
}

#[test]
fn ui_glyph_coverage_passes_when_all_chars_present_and_flags_missing() {
    let dir = scratch("glyphs");
    write_minimal_font(&dir, &['H', 'i', 'O', 'K']);
    let scene_path = dir.join("scenes/main.scene.json");

    let ok_scene: Scene = serde_json::from_str(
        r#"{"version":1,"name":"ok","canvas":{"width":320,"height":240},"root_entities":[],"ui":{"root":{"type":"stack","children":[{"type":"text","name":"title","text":"Hi"},{"type":"button","name":"go","label":"OK"}]}}}"#,
    )
    .unwrap();
    let mut ok_report = ValidationReport::default();
    validate_ui_glyph_coverage(
        "scenes/main.scene.json",
        &ok_scene,
        &scene_path,
        &mut ok_report,
    );
    assert!(ok_report.errors.is_empty(), "{:?}", ok_report.errors);

    let bad_scene: Scene = serde_json::from_str(
        r#"{"version":1,"name":"bad","canvas":{"width":320,"height":240},"root_entities":[],"ui":{"root":{"type":"stack","children":[{"type":"text","name":"title","text":"HiZ"}]}}}"#,
    )
    .unwrap();
    let mut bad_report = ValidationReport::default();
    validate_ui_glyph_coverage(
        "scenes/main.scene.json",
        &bad_scene,
        &scene_path,
        &mut bad_report,
    );
    assert_eq!(bad_report.errors.len(), 1, "{:?}", bad_report.errors);
    assert_eq!(bad_report.errors[0].code, "MISSING_GLYPH");
    assert!(
        bad_report.errors[0].message.contains('Z'),
        "{:?}",
        bad_report.errors[0]
    );
    assert!(
        bad_report.errors[0].path.contains("title"),
        "{:?}",
        bad_report.errors[0]
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn discover_project_scenes_is_sorted_and_skips_excluded_dirs() {
    let dir = scratch("discover");
    fs::write(dir.join("scenes/main.scene.json"), "{}").unwrap();
    fs::write(dir.join("scenes/b_level.scene.json"), "{}").unwrap();
    fs::write(dir.join("scenes/a_world.scene3d.json"), "{}").unwrap();
    for excluded in [
        "target",
        "dist",
        "android/app/build",
        ".gradle",
        ".mp",
        "goldens",
    ] {
        fs::create_dir_all(dir.join(excluded)).unwrap();
        fs::write(dir.join(excluded).join("ignored.scene.json"), "{}").unwrap();
    }
    let found: Vec<String> = discover_project_scenes(&dir)
        .into_iter()
        .map(|p| {
            p.strip_prefix(&dir)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    assert_eq!(
        found,
        vec![
            "scenes/a_world.scene3d.json",
            "scenes/b_level.scene.json",
            "scenes/main.scene.json",
        ]
    );
    let _ = fs::remove_dir_all(&dir);
}
