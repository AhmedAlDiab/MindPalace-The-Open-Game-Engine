//! `mp new`: template dispatch and the machine-readable report.
//!
//! `mp new --json` prints one line of JSON so agents and CI can read the
//! result without parsing prose.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::CliError;

/// Summary of one scaffold run.
#[derive(Clone, Debug)]
pub struct ScaffoldReport {
    pub project: String,
    pub template: String,
    pub genre: Option<String>,
    pub android: bool,
    pub files_written: usize,
    pub entry_source: String,
}

impl ScaffoldReport {
    /// Machine-readable scaffold report including exact project/source paths.
    pub fn to_json(&self, path: &Path) -> Value {
        let project_dir = std::path::absolute(path)
            .unwrap_or_else(|_| path.to_path_buf())
            .display()
            .to_string();
        let scene_path = Path::new(&project_dir)
            .join(crate::manifest::DEFAULT_SCENE)
            .display()
            .to_string();
        let entry_path = Path::new(&project_dir)
            .join(&self.entry_source)
            .display()
            .to_string();
        let mut value = json!({
            "ok": true,
            "path": path.display().to_string(),
            "project_dir": project_dir,
            "scene_path": scene_path,
            "entry_source": entry_path,
            "project": self.project,
            "template": self.template,
            "android": self.android,
            "files_written": self.files_written,
        });
        if let Some(genre) = &self.genre {
            value["genre"] = json!(genre);
        }
        value
    }
}

/// Write a starter project using the requested template and optional genre skeleton.
pub fn scaffold_with_options(
    root: &Path,
    name: &str,
    template: Option<&str>,
    genre: Option<&str>,
    engine_flag: Option<&Path>,
) -> Result<ScaffoldReport, CliError> {
    let parsed_genre = genre
        .map(crate::genre_templates::Genre::parse)
        .transpose()?;
    let template = template.unwrap_or("empty");
    // Validate the derived package before creating the destination. In
    // particular, a project named `class` would derive
    // `com.mindpalace.class`, which Java rejects even though the name is
    // otherwise safe to sanitize.
    crate::manifest::validate_game_id(&crate::scaffold::app_id(name))?;
    match template {
        // Data-only projects: the scene runs in `mp_player`, so no Cargo
        // project is written. `2d-arcade` only changes the starter scene and
        // the fixed systems the player runs.
        "empty" | "2d-arcade" => {
            crate::project::scaffold(root, name)?;
            crate::scaffold::write_data_project(root, name)?;
        }
        "rust" => {
            crate::project::scaffold(root, name)?;
            match crate::engine_path::resolve_engine_root(engine_flag) {
                Ok(engine) => {
                    let path = std::path::absolute(engine.path)
                        .map_err(|error| CliError::asset(error.to_string()))?;
                    crate::scaffold::write_rust_project(root, name, &path)?;
                }
                Err(_) if engine_flag.is_none() => {
                    crate::scaffold::write_rust_project_with_mode(
                        root,
                        name,
                        crate::scaffold::EngineDepMode::CratesIo(env!("CARGO_PKG_VERSION")),
                    )?;
                }
                Err(msg) => return Err(CliError::toolchain(msg)),
            }
        }
        "luau" => {
            let engine = crate::engine_path::resolve_engine_root(engine_flag)
                .map_err(CliError::toolchain)?;
            let path = std::path::absolute(engine.path)
                .map_err(|error| CliError::asset(error.to_string()))?;
            crate::project::scaffold(root, name)?;
            crate::scaffold_luau::write_luau_project(root, name, &path)?;
        }
        "3d" => {
            let engine = crate::engine_path::resolve_engine_root(engine_flag)
                .map_err(CliError::toolchain)?;
            let path = std::path::absolute(engine.path)
                .map_err(|error| CliError::asset(error.to_string()))?;
            crate::project::scaffold(root, name)?;
            crate::scaffold_3d::write_3d_project(root, name, &path)?;
        }
        "slice" => {
            let engine = crate::engine_path::resolve_engine_root(engine_flag)
                .map_err(CliError::toolchain)?;
            let path = std::path::absolute(engine.path)
                .map_err(|error| CliError::asset(error.to_string()))?;
            crate::project::scaffold(root, name)?;
            crate::scaffold_slice::write_slice_project(root, name, &path)?;
        }
        other => {
            return Err(CliError::validation(format!(
                "unknown template `{other}`; expected `empty`, `2d-arcade`, `rust`, `luau`, `3d` or `slice`"
            )));
        }
    }
    if let Some(selected) = parsed_genre {
        crate::genre_templates::apply_genre(root, selected)?;
    }
    crate::manifest::Manifest::load(root)?;
    let entry_source = match template {
        "rust" | "3d" | "slice" => "core/src/lib.rs",
        "luau" => "scripts/main.luau",
        _ => crate::manifest::DEFAULT_SCENE,
    }
    .to_owned();
    Ok(ScaffoldReport {
        project: name.to_owned(),
        template: template.to_owned(),
        genre: parsed_genre.map(|g| g.as_str().to_owned()),
        android: root.join("android").is_dir(),
        files_written: count_files(root),
        entry_source,
    })
}

/// Number of files and directories under `root`.
fn count_files(root: &Path) -> usize {
    let mut total = 0;
    let mut stack: Vec<PathBuf> = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else {
                total += 1;
            }
        }
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_files_recursively() {
        let root = std::env::temp_dir().join(format!("mp-new-count-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        std::fs::write(root.join("a/one.txt"), "1").unwrap();
        std::fs::write(root.join("a/b/two.txt"), "2").unwrap();
        assert_eq!(count_files(&root), 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn report_serializes_the_contract() {
        let report = ScaffoldReport {
            project: "game".into(),
            template: "rust".into(),
            genre: None,
            android: true,
            files_written: 7,
            entry_source: "core/src/lib.rs".into(),
        };
        let value = report.to_json(Path::new("out"));
        assert_eq!(value["ok"], json!(true));
        assert_eq!(value["project"], json!("game"));
        assert_eq!(value["template"], json!("rust"));
        assert_eq!(value["android"], json!(true));
        assert_eq!(value["files_written"], json!(7));
        assert!(value["path"].as_str().unwrap().contains("out"));
        assert!(value["project_dir"].as_str().unwrap().contains("out"));
        assert!(Path::new(value["entry_source"].as_str().unwrap()).ends_with("core/src/lib.rs"));
    }
}
