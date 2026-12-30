//! Conformance tests keeping `mp_schema` structs, CLI field tables,
//! `mp explain` error codes, and `docs/CLI_REFERENCE.md` anchors in sync.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

fn workspace_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("crates dir")
        .parent()
        .expect("workspace root")
        .to_path_buf()
}

fn read(rel: &str) -> String {
    std::fs::read_to_string(workspace_root().join(rel))
        .unwrap_or_else(|e| panic!("failed to read {rel}: {e}"))
}

fn extract_struct_fields(source: &str, struct_name: &str) -> Vec<String> {
    let marker = format!("pub struct {struct_name} {{");
    let start = source
        .find(&marker)
        .unwrap_or_else(|| panic!("could not find `{marker}`"))
        + marker.len();
    let rest = &source[start..];
    let mut fields = Vec::new();
    let mut rename_override: Option<String> = None;
    for line in rest.lines() {
        let trimmed = line.trim();
        if trimmed == "}" {
            break;
        }
        if let Some(idx) = trimmed.find("rename = \"") {
            let after = &trimmed[idx + 10..];
            if let Some(end) = after.find('"') {
                rename_override = Some(after[..end].to_owned());
            }
        }
        if let Some(after_pub) = trimmed.strip_prefix("pub ")
            && let Some((name, _ty)) = after_pub.split_once(':')
        {
            let name = name.trim();
            if name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                fields.push(rename_override.take().unwrap_or_else(|| name.to_owned()));
                continue;
            }
        }
        if !trimmed.starts_with("#[") && !trimmed.starts_with("//") && !trimmed.is_empty() {
            rename_override = None;
        }
    }
    fields
}

fn collect_rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_rs_files(&path, out);
        } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
            out.push(path);
        }
    }
}

fn extract_report_error_codes(source: &str) -> BTreeSet<String> {
    let mut codes = BTreeSet::new();
    let mut rest = source;
    while let Some(idx) = rest.find("report.error(") {
        let call = &rest[idx..];
        let end = call.find(");").unwrap_or(call.len());
        let snippet = &call[..end];
        let mut s = snippet;
        while let Some(q1) = s.find('"') {
            let after = &s[q1 + 1..];
            let Some(q2) = after.find('"') else { break };
            let lit = &after[..q2];
            if lit.len() >= 3
                && lit.contains('_')
                && lit
                    .chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
            {
                codes.insert(lit.to_owned());
            }
            s = &after[q2 + 1..];
        }
        rest = &rest[idx + "report.error(".len()..];
    }
    codes
}

fn heading_slug(heading: &str) -> String {
    let mut out = String::new();
    for ch in heading.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if ch == ' ' || ch == '-' {
            out.push('-');
        }
    }
    while out.contains("--") {
        out = out.replace("--", "-");
    }
    out.trim_matches('-').to_owned()
}

#[test]
fn component_names_and_valid_fields_cover_mp_schema_components() {
    let schema_src = read("crates/mp_schema/src/lib.rs");
    let components_src = if schema_src.contains("pub struct Components {") {
        schema_src
    } else {
        read("crates/mp_schema/src/components.rs")
    };
    let fields = extract_struct_fields(&components_src, "Components");
    assert!(!fields.is_empty(), "expected mp_schema::Components fields");

    let extract_src = read("crates/mp_cli/src/map_command/extract.rs");
    let hints_src = read("crates/mp_cli/src/validate_hints.rs");
    let comp_fn_start = extract_src
        .find("fn component_names(")
        .expect("component_names fn");
    let comp_fn_end = extract_src[comp_fn_start..]
        .find("\n}")
        .map(|i| comp_fn_start + i)
        .unwrap_or(extract_src.len());
    let comp_fn = &extract_src[comp_fn_start..comp_fn_end];

    let hints_start = hints_src
        .find("fn valid_fields_for(")
        .expect("valid_fields_for fn");
    let hints_fn = &hints_src[hints_start..];

    for field in &fields {
        assert!(
            comp_fn.contains(&format!("components.{field}.is_some()"))
                || comp_fn.contains(&format!("\"{field}\"")),
            "map_command/extract.rs component_names missing field `{field}`"
        );
        let normalized = field.to_ascii_lowercase().replace('_', "");
        assert!(
            hints_fn.contains(&format!("\"{field}\""))
                || hints_fn.contains(&format!("components.{normalized}")),
            "validate_hints.rs valid_fields_for missing field `{field}`"
        );
    }
}

#[test]
fn scene_fields_covers_mp_schema_scene() {
    let schema_src = read("crates/mp_schema/src/lib.rs");
    let fields = extract_struct_fields(&schema_src, "Scene");
    assert!(!fields.is_empty(), "expected mp_schema::Scene fields");

    let target_src = read("crates/mp_cli/src/scene_command/target.rs");
    let arr_start = target_src
        .find("const SCENE_FIELDS:")
        .expect("SCENE_FIELDS const");
    let arr_end = target_src[arr_start..]
        .find("];")
        .map(|i| arr_start + i)
        .unwrap_or(target_src.len());
    let arr_body = &target_src[arr_start..arr_end];

    for field in &fields {
        assert!(
            arr_body.contains(&format!("\"{field}\"")),
            "scene_command/target.rs SCENE_FIELDS missing field `{field}`"
        );
    }
}

#[test]
fn all_schema_error_codes_resolve_in_mp_explain() {
    let schema_dir = workspace_root().join("crates/mp_schema/src");
    let mut files = Vec::new();
    collect_rs_files(&schema_dir, &mut files);
    let mut codes = BTreeSet::new();
    for file in files {
        let content = std::fs::read_to_string(&file).expect("read rs file");
        codes.extend(extract_report_error_codes(&content));
    }
    assert!(!codes.is_empty(), "expected schema error codes");

    let mp = env!("CARGO_BIN_EXE_mp");
    for code in &codes {
        let out = Command::new(mp)
            .args(["explain", code, "--json"])
            .output()
            .expect("run mp explain");
        assert!(
            out.status.success(),
            "mp explain `{code}` failed: {}",
            String::from_utf8_lossy(&out.stdout)
        );
    }
}

#[test]
fn explain_doc_anchors_exist_in_cli_reference() {
    let cli_ref = read("docs/CLI_REFERENCE.md");
    let slugs: BTreeSet<String> = cli_ref
        .lines()
        .filter_map(|line| {
            let trimmed = line.trim_start();
            trimmed
                .starts_with('#')
                .then(|| heading_slug(trimmed.trim_start_matches('#')))
        })
        .collect();

    let explain_src = read("crates/mp_cli/src/explain_command.rs");
    let mut rest = explain_src.as_str();
    let mut checked = 0usize;
    while let Some(idx) = rest.find("docs/CLI_REFERENCE.md#") {
        let after = &rest[idx + "docs/CLI_REFERENCE.md#".len()..];
        let end = after.find('"').unwrap_or(after.len());
        let fragment = &after[..end];
        assert!(
            slugs.contains(fragment),
            "explain_command.rs doc_anchor `#{fragment}` not found in docs/CLI_REFERENCE.md"
        );
        checked += 1;
        rest = &after[end..];
    }
    assert!(checked > 0, "expected at least one CLI_REFERENCE anchor");
}
