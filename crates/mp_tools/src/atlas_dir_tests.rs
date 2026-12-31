//! Directory-bake tests: determinism, trim + bleed pixels and clean failures.

use super::*;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mp-atlas-dir-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn write_png(path: &Path, w: u32, h: u32, rgba: &[u8]) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    image::save_buffer(path, rgba, w, h, image::ColorType::Rgba8).unwrap();
}

fn solid(w: u32, h: u32, pixel: [u8; 4]) -> Vec<u8> {
    pixel.repeat(w as usize * h as usize)
}

#[test]
fn trim_records_source_and_bleeds_the_corner_texel() {
    let dir = scratch("trim");
    let mut pixels = solid(4, 4, [0, 0, 0, 0]);
    for y in 1..3 {
        for x in 1..3 {
            let at = ((y * 4 + x) * 4) as usize;
            pixels[at..at + 4].copy_from_slice(&[255, 0, 0, 255]);
        }
    }
    write_png(&dir.join("red.png"), 4, 4, &pixels);

    let report = bake_atlas_directory(&dir, dir.join("sheet"), &AtlasBakeOptions::default())
        .expect("bake succeeds");
    assert_eq!(report.trimmed, 1);
    let meta: AtlasMeta =
        serde_json::from_str(&std::fs::read_to_string(dir.join("sheet.atlas.json")).unwrap())
            .unwrap();
    let frame = meta.frames.get("red").expect("frame named after the file");
    assert_eq!((frame.w, frame.h), (2, 2));
    assert_eq!((frame.trim_x, frame.trim_y), (Some(1), Some(1)));
    assert_eq!((frame.source_w, frame.source_h), (Some(4), Some(4)));

    let rgba = std::fs::read(dir.join("sheet.atlas.rgba")).unwrap();
    let texel = |x: u32, y: u32| {
        let at = ((y * meta.width + x) * 4) as usize;
        [rgba[at], rgba[at + 1], rgba[at + 2], rgba[at + 3]]
    };
    // Bleed corner replicating the sprite's top-left texel.
    assert_eq!(texel(frame.x - 1, frame.y - 1), [255, 0, 0, 255]);
    // Outside the bleed, the padding ring stays transparent.
    assert_eq!(texel(frame.x - 2, frame.y - 2), [0, 0, 0, 0]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn atlas_dir_no_trim_preserves_full_frame_bounds() {
    let dir = scratch("no-trim");
    let mut pixels = solid(4, 4, [0, 0, 0, 0]);
    for y in 1..3 {
        for x in 1..3 {
            let at = ((y * 4 + x) * 4) as usize;
            pixels[at..at + 4].copy_from_slice(&[255, 0, 0, 255]);
        }
    }
    write_png(&dir.join("red.png"), 4, 4, &pixels);
    let options = AtlasBakeOptions {
        trim: false,
        ..AtlasBakeOptions::default()
    };
    let report = bake_atlas_directory(&dir, dir.join("sheet"), &options).unwrap();
    assert_eq!(report.trimmed, 0);
    let meta: AtlasMeta =
        serde_json::from_str(&std::fs::read_to_string(dir.join("sheet.atlas.json")).unwrap())
            .unwrap();
    let frame = meta.frames.get("red").unwrap();
    assert_eq!((frame.w, frame.h), (4, 4));
    assert_eq!((frame.trim_x, frame.trim_y), (None, None));
    assert_eq!((frame.source_w, frame.source_h), (None, None));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn two_runs_produce_identical_bytes() {
    let dir = scratch("determinism");
    let source = dir.join("src");
    write_png(&source.join("b.png"), 8, 4, &solid(8, 4, [0, 255, 0, 255]));
    write_png(&source.join("a.png"), 4, 8, &solid(4, 8, [0, 0, 255, 255]));
    write_png(
        &source.join("sub/c.png"),
        6,
        6,
        &solid(6, 6, [9, 9, 9, 255]),
    );

    bake_atlas_directory(&source, dir.join("one"), &AtlasBakeOptions::default()).unwrap();
    let json_once = std::fs::read(dir.join("one.atlas.json")).unwrap();
    let rgba_once = std::fs::read(dir.join("one.atlas.rgba")).unwrap();
    // Re-bake the same inputs to the same prefix: a second run must reproduce
    // both files byte for byte.
    let _ = std::fs::remove_file(dir.join("one.atlas.json"));
    let _ = std::fs::remove_file(dir.join("one.atlas.rgba"));
    bake_atlas_directory(&source, dir.join("one"), &AtlasBakeOptions::default()).unwrap();
    assert_eq!(
        json_once,
        std::fs::read(dir.join("one.atlas.json")).unwrap(),
        "atlas.json must be byte-identical across runs"
    );
    assert_eq!(
        rgba_once,
        std::fs::read(dir.join("one.atlas.rgba")).unwrap(),
        "atlas.rgba must be byte-identical across runs"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn nested_names_keep_forward_slashes() {
    let dir = scratch("nested");
    write_png(
        &dir.join("ui/buttons/ok.png"),
        2,
        2,
        &solid(2, 2, [1, 2, 3, 255]),
    );
    bake_atlas_directory(&dir, dir.join("sheet"), &AtlasBakeOptions::default()).unwrap();
    let meta: AtlasMeta =
        serde_json::from_str(&std::fs::read_to_string(dir.join("sheet.atlas.json")).unwrap())
            .unwrap();
    assert!(
        meta.frames.contains_key("ui/buttons/ok"),
        "{:?}",
        meta.frames.keys()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn same_stem_in_different_subdirectories_do_not_collide() {
    let dir = scratch("same-stem");
    write_png(
        &dir.join("tiles/gem.png"),
        2,
        2,
        &solid(2, 2, [255, 0, 0, 255]),
    );
    write_png(
        &dir.join("items/gem.png"),
        2,
        2,
        &solid(2, 2, [0, 255, 0, 255]),
    );
    let report = bake_atlas_directory(&dir, dir.join("sheet"), &AtlasBakeOptions::default())
        .expect("distinct relative paths must not collide");
    assert_eq!(report.frame_count, 2);
    let meta: AtlasMeta =
        serde_json::from_str(&std::fs::read_to_string(dir.join("sheet.atlas.json")).unwrap())
            .unwrap();
    assert!(
        meta.frames.contains_key("tiles/gem"),
        "{:?}",
        meta.frames.keys()
    );
    assert!(
        meta.frames.contains_key("items/gem"),
        "{:?}",
        meta.frames.keys()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sprites_larger_than_max_size_fail_without_writing() {
    let dir = scratch("overflow");
    write_png(
        &dir.join("big.png"),
        1500,
        40,
        &solid(1500, 40, [1, 1, 1, 255]),
    );
    let options = AtlasBakeOptions {
        max_size: 1024,
        ..AtlasBakeOptions::default()
    };
    let error = bake_atlas_directory(&dir, dir.join("sheet"), &options).unwrap_err();
    assert!(error.contains("big"), "{error}");
    assert!(!dir.join("sheet.atlas.json").exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_empty_directory_is_a_clear_error() {
    let dir = scratch("empty");
    let error =
        bake_atlas_directory(&dir, dir.join("sheet"), &AtlasBakeOptions::default()).unwrap_err();
    assert!(error.contains("no .png files"), "{error}");
    let _ = std::fs::remove_dir_all(&dir);
}
#[test]
fn impossible_atlas_border_rejected_before_decoding() {
    for padding in [8192, u32::MAX] {
        let options = AtlasBakeOptions {
            padding,
            ..Default::default()
        };
        assert!(
            bake_atlas_directory("missing", "unused", &options)
                .unwrap_err()
                .contains("padding")
        );
    }
}

#[test]
fn collect_pngs_rejects_depth_above_64() {
    let root = scratch("depth");
    let path = (0..64).fold(root.clone(), |p, _| p.join("d"));
    std::fs::create_dir_all(&path).unwrap();
    assert!(collect_pngs(&root, &root, &mut vec![]).is_ok());
    std::fs::create_dir(path.join("d")).unwrap();
    assert!(
        collect_pngs(&root, &root, &mut vec![])
            .unwrap_err()
            .contains("depth")
    );
    std::fs::remove_dir_all(root).unwrap();
}
#[cfg(any(unix, windows))]
#[test]
fn collect_pngs_terminates_on_ancestor_link_and_rejects_escape() {
    let root = scratch("links");
    let child = root.join("child");
    std::fs::create_dir(&child).unwrap();
    std::fs::write(child.join("frame.PNG"), []).unwrap();
    let link = |dest: &Path, link: &Path| {
        #[cfg(unix)]
        std::os::unix::fs::symlink(dest, link).unwrap();
        #[cfg(windows)]
        assert!(
            std::process::Command::new("cmd")
                .args(["/D", "/C", "mklink", "/J"])
                .arg(link)
                .arg(dest)
                .output()
                .unwrap()
                .status
                .success()
        );
    };
    link(&root, &child.join("back"));
    let mut files = vec![];
    collect_pngs(&root, &root, &mut files).unwrap();
    assert_eq!(files, [("child/frame".into(), child.join("frame.PNG"))]);
    link(root.parent().unwrap(), &root.join("escape"));
    assert!(
        collect_pngs(&root, &root, &mut vec![])
            .unwrap_err()
            .contains("outside")
    );
    std::fs::remove_dir_all(root).unwrap();
}
