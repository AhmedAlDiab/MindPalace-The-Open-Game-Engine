//! `mp scene codegen`: emit deterministic typed Rust or Luau scene name constants.

use std::collections::BTreeSet;
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use mp_schema::{Scene, WidgetDef};
use serde_json::{Value, json};

use crate::CliError;

#[path = "codegen_emit.rs"]
mod emit;
pub(crate) use emit::CodegenLang;

/// Run `mp scene codegen` on a scene file or project directory.
pub(crate) fn run_codegen(
    path: &Path,
    lang: CodegenLang,
    out: Option<&Path>,
    json_output: bool,
    verbose: bool,
) -> Result<u8, CliError> {
    let scene_path = crate::project::resolve_scene(path)?;
    let raw = std::fs::read_to_string(&scene_path).map_err(|error| {
        CliError::asset(format!("could not read {}: {error}", scene_path.display()))
    })?;
    let scene_label = scene_path.display().to_string();
    let scene: Scene = mp_schema::validate_scene(&scene_label, &raw)
        .map_err(|report| CliError::validation_with_report("scene failed validation", report))?;
    let expanded = mp_schema::expand_prefab_instances(&scene)
        .map_err(|error| CliError::validation(format!("prefab expansion failed: {error}")))?;

    let mut entity_names = BTreeSet::new();
    for entity in scene.root_entities.iter().chain(expanded.iter()) {
        if let Some(name) = entity.name.as_deref()
            && !name.is_empty()
        {
            entity_names.insert(name.to_owned());
        }
    }
    let mut ui_names = BTreeSet::new();
    if let Some(ui) = &scene.ui {
        collect_ui_names(&ui.root, &mut ui_names);
    }

    let entity_entries = emit::assign_idents(&entity_names);
    let ui_entries = emit::assign_idents(&ui_names);
    let code = match lang {
        CodegenLang::Rust => emit::emit_rust(&entity_entries, &ui_entries),
        CodegenLang::Luau => emit::emit_luau(&entity_entries, &ui_entries),
    };

    if let Some(out_path) = out {
        validate_out_path(out_path)?;
        write_file_atomic(out_path, code.as_bytes())?;
    }
    let out_str = out.map(|p| p.display().to_string());
    if json_output {
        let mut payload = json!({
            "ok": true,
            "command": "scene codegen",
            "scene": scene_label,
            "lang": lang.as_str(),
            "entity_count": entity_entries.len(),
            "ui_count": ui_entries.len(),
            "out": out_str,
            "bytes": code.len(),
        });
        if out.is_none() {
            payload["code"] = Value::String(code);
        }
        crate::print_json_with(&payload, verbose);
    } else if let Some(dest) = out_str {
        println!(
            "scene codegen: lang={} entities={} ui={} out={dest} bytes={}",
            lang.as_str(),
            entity_entries.len(),
            ui_entries.len(),
            code.len()
        );
    } else {
        print!("{code}");
    }
    Ok(0)
}

fn collect_ui_names(def: &WidgetDef, out: &mut BTreeSet<String>) {
    let (name, children): (Option<&str>, &[WidgetDef]) = match def {
        WidgetDef::Stack(s) => (s.name.as_deref(), &s.children),
        WidgetDef::Text(t) => (t.name.as_deref(), &[]),
        WidgetDef::Button(b) => (b.name.as_deref(), &[]),
        WidgetDef::Toggle(t) => (t.name.as_deref(), &[]),
        WidgetDef::Slider(s) => (s.name.as_deref(), &[]),
        WidgetDef::Scroll(s) => (s.name.as_deref(), &s.children),
        WidgetDef::Image(i) => (i.name.as_deref(), &[]),
        WidgetDef::Modal(m) => (m.name.as_deref(), &m.children),
        WidgetDef::ProgressBar(p) => (p.name.as_deref(), &[]),
        WidgetDef::Gauge(g) => (g.name.as_deref(), &[]),
        WidgetDef::Badge(b) => (b.name.as_deref(), &[]),
        WidgetDef::GridLayout(g) => (g.name.as_deref(), &g.children),
        WidgetDef::RadialDial(r) => (r.name.as_deref(), &[]),
    };
    if let Some(n) = name
        && !n.is_empty()
    {
        out.insert(n.to_owned());
    }
    for child in children {
        collect_ui_names(child, out);
    }
}

fn validate_out_path(out: &Path) -> Result<(), CliError> {
    if out.as_os_str().is_empty() {
        return Err(CliError::validation("output path must not be empty"));
    }
    if out.components().any(|c| matches!(c, Component::ParentDir)) {
        return Err(CliError::validation(format!(
            "output path must not contain `..`: {}",
            out.display()
        )));
    }
    if let Ok(meta) = std::fs::symlink_metadata(out)
        && (meta.file_type().is_symlink() || meta.is_dir())
    {
        return Err(CliError::validation(format!(
            "output path must be a regular file, not a symlink or directory: {}",
            out.display()
        )));
    }
    if let Some(parent) = out.parent().filter(|p| !p.as_os_str().is_empty())
        && std::fs::symlink_metadata(parent).is_ok_and(|m| m.file_type().is_symlink())
    {
        return Err(CliError::validation(format!(
            "output parent directory must not be a symlink: {}",
            parent.display()
        )));
    }
    Ok(())
}

fn write_file_atomic(out: &Path, bytes: &[u8]) -> Result<(), CliError> {
    let dir = out
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    std::fs::create_dir_all(&dir)
        .map_err(|e| CliError::asset(format!("could not create {}: {e}", dir.display())))?;
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let (tmp_path, mut file) = loop {
        let path = dir.join(format!(
            ".mp-codegen-{}-{}.tmp",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(f) => break (path, f),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                return Err(CliError::asset(format!(
                    "could not create temp file in {}: {e}",
                    dir.display()
                )));
            }
        }
    };
    if let Err(e) = file
        .write_all(bytes)
        .and_then(|()| file.flush())
        .and_then(|()| file.sync_all())
    {
        drop(file);
        let _ = std::fs::remove_file(&tmp_path);
        return Err(CliError::asset(format!("could not write temp file: {e}")));
    }
    drop(file);
    std::fs::rename(&tmp_path, out).map_err(|e| {
        let _ = std::fs::remove_file(&tmp_path);
        CliError::asset(format!("could not replace {}: {e}", out.display()))
    })
}
