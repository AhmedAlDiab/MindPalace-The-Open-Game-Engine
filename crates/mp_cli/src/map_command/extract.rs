//! Scene/UI/asset/Rust extraction helpers for mp map.
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::rust_tools::cargo_scope;

#[derive(Default)]
pub(crate) struct UiEntry {
    pub(crate) path: String,
    pub(crate) kind: String,
    pub(crate) label: Option<String>,
}

#[derive(Default)]
pub(crate) struct RustIndex {
    pub(crate) packages: Vec<String>,
    pub(crate) files: Vec<String>,
    pub(crate) symbols: Vec<Value>,
    pub(crate) kinds: BTreeMap<String, usize>,
}

pub(crate) fn entity_entries(scene: &mp_schema::Scene) -> Vec<Value> {
    let ids = mp_schema::assign_ids(&scene.root_entities);
    let mut pairs: Vec<(u64, &mp_schema::EntityDef)> =
        ids.iter().copied().zip(&scene.root_entities).collect();
    pairs.sort_by_key(|(id, _)| *id);
    pairs
        .into_iter()
        .map(|(id, entity)| {
            let mut entry = json!({
                "id": id,
                "components": component_names(&entity.components),
            });
            if let Some(name) = &entity.name {
                entry["name"] = json!(name);
            }
            entry
        })
        .collect()
}

fn component_names(components: &mp_schema::Components) -> Vec<&'static str> {
    let mut names = Vec::new();
    if components.parent.is_some() {
        names.push("Parent");
    }
    if components.transform.is_some() {
        names.push("Transform");
    }
    if components.camera_2d.is_some() {
        names.push("Camera2D");
    }
    if components.shape_sdf.is_some() {
        names.push("ShapeSdf");
    }
    if components.sprite_renderer.is_some() {
        names.push("SpriteRenderer");
    }
    if components.sprite_options.is_some() {
        names.push("SpriteOptions");
    }
    if components.nine_slice.is_some() {
        names.push("NineSlice");
    }
    if components.text_msdf.is_some() {
        names.push("TextMsdf");
    }
    if components.collider.is_some() {
        names.push("Collider2d");
    }
    if components.material_2d.is_some() {
        names.push("Material2d");
    }
    if components.screen_space.is_some() {
        names.push("ScreenSpace");
    }
    if components.tilemap.is_some() {
        names.push("Tilemap");
    }
    if components.visible.is_some() {
        names.push("Visible");
    }
    if components.mesh_3d.is_some() {
        names.push("Mesh3D");
    }
    if components.camera_3d.is_some() {
        names.push("Camera3D");
    }
    if components.custom.is_some() {
        names.push("Custom");
    }
    names.sort_unstable();
    names
}

pub(crate) fn walk_widget(widget: &mp_schema::WidgetDef, path: String, out: &mut Vec<UiEntry>) {
    use mp_schema::WidgetDef;
    let (kind, label, children): (&str, Option<String>, &[WidgetDef]) = match widget {
        WidgetDef::Stack(stack) => ("stack", None, &stack.children),
        WidgetDef::Text(text) => ("text", Some(text.text.clone()), &[]),
        WidgetDef::Button(button) => ("button", Some(button.label.clone()), &[]),
        WidgetDef::Toggle(toggle) => ("toggle", Some(toggle.label.clone()), &[]),
        WidgetDef::Slider(_) => ("slider", None, &[]),
        WidgetDef::Scroll(scroll) => ("scroll", None, &scroll.children),
        WidgetDef::Image(image) => ("image", Some(image.sprite.clone()), &[]),
        WidgetDef::Modal(modal) => ("modal", None, &modal.children),
        WidgetDef::ProgressBar(_) => ("progress_bar", None, &[]),
        WidgetDef::Gauge(_) => ("gauge", None, &[]),
        WidgetDef::Badge(badge) => ("badge", Some(badge.label.clone()), &[]),
        WidgetDef::GridLayout(grid) => ("grid_layout", None, &grid.children),
        WidgetDef::RadialDial(_) => ("radial_dial", None, &[]),
    };
    out.push(UiEntry {
        path: path.clone(),
        kind: kind.to_owned(),
        label,
    });
    for (index, child) in children.iter().enumerate() {
        walk_widget(child, format!("{path}.children[{index}]"), out);
    }
}

pub(crate) fn ui_json(entry: &UiEntry) -> Value {
    let mut value = json!({"path": entry.path, "type": entry.kind});
    if let Some(label) = &entry.label {
        value["label"] = json!(label);
    }
    value
}

/// Normalize an authored asset reference against the scene directory.
fn normalize_ref(scene_dir: &str, reference: &str) -> String {
    let reference = reference.replace('\\', "/");
    let relative = reference.starts_with("../") || reference == ".." || reference.starts_with("./");
    if !relative {
        return reference;
    }
    let mut parts: Vec<&str> = scene_dir
        .split('/')
        .filter(|part| !part.is_empty())
        .collect();
    for part in reference.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if matches!(parts.last(), Some(last) if *last != "..") {
                    parts.pop();
                } else {
                    parts.push("..");
                }
            }
            part => parts.push(part),
        }
    }
    parts.join("/")
}

pub(crate) fn asset_refs(
    scene: &mp_schema::Scene,
    scene_dir: &str,
) -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut atlases = BTreeSet::new();
    let mut fonts = BTreeSet::new();
    let mut frames = BTreeSet::new();
    for entity in &scene.root_entities {
        if let Some(sprite) = &entity.components.sprite_renderer {
            let atlas = normalize_ref(scene_dir, &sprite.atlas);
            frames.insert(format!("{}#{}", atlas, sprite.frame));
            atlases.insert(atlas);
        }
        if let Some(nine) = &entity.components.nine_slice {
            let atlas = normalize_ref(scene_dir, &nine.atlas);
            frames.insert(format!("{}#{}", atlas, nine.frame));
            atlases.insert(atlas);
        }
        if let Some(text) = &entity.components.text_msdf {
            fonts.insert(normalize_ref(scene_dir, &text.font));
        }
    }
    fn collect_images(
        widget: &mp_schema::WidgetDef,
        scene_dir: &str,
        frames: &mut BTreeSet<String>,
    ) {
        use mp_schema::WidgetDef;
        match widget {
            WidgetDef::Stack(stack) => stack
                .children
                .iter()
                .for_each(|child| collect_images(child, scene_dir, frames)),
            WidgetDef::Scroll(scroll) => scroll
                .children
                .iter()
                .for_each(|child| collect_images(child, scene_dir, frames)),
            WidgetDef::Modal(modal) => modal
                .children
                .iter()
                .for_each(|child| collect_images(child, scene_dir, frames)),
            WidgetDef::GridLayout(grid) => grid
                .children
                .iter()
                .for_each(|child| collect_images(child, scene_dir, frames)),
            WidgetDef::Image(image) => {
                let atlas_owned;
                let atlas = match image.atlas.as_deref() {
                    Some(reference) => {
                        atlas_owned = normalize_ref(scene_dir, reference);
                        atlas_owned.as_str()
                    }
                    None => "",
                };
                frames.insert(if atlas.is_empty() {
                    image.sprite.clone()
                } else {
                    format!("{atlas}#{}", image.sprite)
                });
            }
            _ => {}
        }
    }
    if let Some(ui) = &scene.ui {
        collect_images(&ui.root, scene_dir, &mut frames);
    }
    (
        atlases.into_iter().collect(),
        fonts.into_iter().collect(),
        frames.into_iter().collect(),
    )
}

pub(crate) fn rust_index(input: &Path) -> RustIndex {
    let Some(scope) = cargo_scope(input) else {
        return RustIndex::default();
    };
    let scope_root = scope.root.clone();
    let mut files = Vec::new();
    for dir in scope.package_dirs() {
        collect_rs_files(&dir.join("src"), &mut files);
    }
    files.sort();
    files.dedup();
    let mut index = RustIndex {
        packages: scope.package_names(),
        files: Vec::new(),
        symbols: Vec::new(),
        kinds: BTreeMap::new(),
    };
    for file in &files {
        index.files.push(relative_path(&scope_root, file));
        let Ok(text) = std::fs::read_to_string(file) else {
            continue;
        };
        for line in text.lines() {
            if let Some((kind, name)) = parse_symbol(line) {
                *index.kinds.entry(kind.to_owned()).or_default() += 1;
                index.symbols.push(json!({
                    "file": relative_path(&scope_root, file),
                    "kind": kind,
                    "name": name,
                }));
            }
        }
    }
    index
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
    paths.sort();
    for path in paths {
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "rs") {
            out.push(path);
        }
    }
}

/// Lightweight `pub`/plain item extraction: first identifier after a known
/// item keyword. Comments are skipped; macros are not expanded.
fn parse_symbol(line: &str) -> Option<(&'static str, String)> {
    let trimmed = line.trim_start();
    if trimmed.starts_with("//") {
        return None;
    }
    let trimmed = strip_pub_visibility(trimmed)?;
    for (prefix, kind) in [
        ("const fn ", "fn"),
        ("unsafe fn ", "fn"),
        ("async fn ", "fn"),
        ("fn ", "fn"),
        ("struct ", "struct"),
        ("enum ", "enum"),
        ("trait ", "trait"),
        ("type ", "type"),
        ("const ", "const"),
    ] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            let name: String = rest
                .chars()
                .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
                .collect();
            if !name.is_empty() && name != "self" {
                return Some((kind, name));
            }
        }
    }
    None
}

fn strip_pub_visibility(text: &str) -> Option<&str> {
    let Some(rest) = text.strip_prefix("pub") else {
        return Some(text);
    };
    if !rest.chars().next().is_some_and(char::is_whitespace) && !rest.starts_with('(') {
        return Some(text);
    }
    let rest = rest.trim_start();
    let Some(restricted) = rest.strip_prefix('(') else {
        return Some(rest);
    };
    let (scope, item) = restricted.split_once(')')?;
    let scope = scope.trim();
    let scoped_path = scope
        .strip_prefix("in")
        .is_some_and(|path| path.chars().next().is_some_and(char::is_whitespace));
    if !matches!(scope, "crate" | "super" | "self") && !scoped_path {
        return None;
    }
    Some(item.trim_start())
}

pub(crate) fn relative_path(root: &Path, path: &Path) -> String {
    let shown: PathBuf = match path.strip_prefix(root) {
        Ok(relative) => relative.to_path_buf(),
        Err(_) => path
            .file_name()
            .map(PathBuf::from)
            .unwrap_or_else(|| path.to_path_buf()),
    };
    shown.to_string_lossy().replace('\\', "/")
}

#[test]
fn entity_inventory_includes_material_screen_space_and_tilemap() {
    let scene = serde_json::from_value(json!({
        "version": 1, "name": "map", "canvas": {"width": 64, "height": 64},
        "root_entities": [{"components": {
            "Tilemap": {"tile_size": [8, 8], "legend": {}, "rows": ["."]},
            "Material2d": {"shader": "test.wgsl"}, "ScreenSpace": {}, "Transform": {}
        }}]
    }))
    .unwrap();
    assert_eq!(
        entity_entries(&scene)[0]["components"],
        json!(["Material2d", "ScreenSpace", "Tilemap", "Transform"])
    );
}

#[test]
fn restricted_visibility_keeps_item_kind_and_name() {
    for (line, kind, name) in [
        ("    pub(crate) const fn size()", "fn", "size"),
        ("pub(super) struct Entry;", "struct", "Entry"),
        ("pub(in crate::map) async fn read()", "fn", "read"),
        ("pub (crate) fn spaced()", "fn", "spaced"),
        ("pub\t(super)\tfn tabbed()", "fn", "tabbed"),
        (
            "pub (in crate::map) fn spaced_scope()",
            "fn",
            "spaced_scope",
        ),
        ("pub\t( in\tcrate::map )\ttrait Read {}", "trait", "Read"),
        ("pub\t( super ) type Id = u64;", "type", "Id"),
        ("pub\tfn exported()", "fn", "exported"),
        ("pub const LIMIT: usize = 1;", "const", "LIMIT"),
        ("fn private()", "fn", "private"),
    ] {
        assert_eq!(parse_symbol(line), Some((kind, name.to_owned())), "{line}");
    }
    assert!(parse_symbol("pubfn not_public()").is_none());
    assert!(parse_symbol("pub(inside) fn invalid()").is_none());
    assert!(parse_symbol("// pub(crate) fn ignored()").is_none());
}

#[test]
fn rust_index_expands_virtual_workspace_members() {
    let root = std::env::temp_dir().join(format!("mp-map-vws-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("crates/sim/src")).unwrap();
    std::fs::write(
        root.join("Cargo.toml"),
        "[workspace]\nmembers = [\"crates/*\"]\n",
    )
    .unwrap();
    std::fs::write(
        root.join("crates/sim/Cargo.toml"),
        "[package]\nname = \"vws-sim\"\nversion = \"0.1.0\"\n",
    )
    .unwrap();
    std::fs::write(
        root.join("crates/sim/src/lib.rs"),
        "pub fn step_world() {}\n",
    )
    .unwrap();
    let index = rust_index(&root);
    assert_eq!(index.packages, vec!["vws-sim"]);
    assert_eq!(index.files, vec!["crates/sim/src/lib.rs"]);
    assert!(
        index
            .symbols
            .iter()
            .any(|s| s["name"] == "step_world" && s["kind"] == "fn")
    );
    std::fs::remove_dir_all(&root).unwrap();
}
