//! Relocatable Cargo dependency paths, including an explicit engine checkout.
use std::path::{Component, Path};

pub fn engine_crates(project: &Path, engine: &Path) -> String {
    let project = std::path::absolute(project).unwrap_or_else(|_| project.to_path_buf());
    let engine = std::path::absolute(engine)
        .unwrap_or_else(|_| engine.to_path_buf())
        .join("crates");
    let from: Vec<_> = project.components().collect();
    let to: Vec<_> = engine.components().collect();
    let shared = from.iter().zip(&to).take_while(|(a, b)| a == b).count();
    if shared == 0 {
        return engine.to_string_lossy().replace('\\', "/");
    }
    let mut result = std::path::PathBuf::new();
    for component in &from[shared..] {
        if matches!(component, Component::Normal(_)) {
            result.push("..");
        }
    }
    for component in &to[shared..] {
        result.push(component.as_os_str());
    }
    result.to_string_lossy().replace('\\', "/")
}
