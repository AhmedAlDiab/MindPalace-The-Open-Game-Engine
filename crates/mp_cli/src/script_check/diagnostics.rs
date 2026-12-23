//! Parse GNU ranges without exposing the analyzer command, cwd or raw output.

use std::collections::BTreeMap;
use std::path::Path;

use mp_script::ScriptDiagnostic;

use super::staging::LineMap;

pub(super) fn failure(file: &str, message: &str) -> ScriptDiagnostic {
    ScriptDiagnostic {
        file: file.to_owned(),
        line: 1,
        code: "MP_SCRIPT_TYPE".to_owned(),
        message: message.to_owned(),
    }
}

fn location(text: &str) -> Option<(&str, u32)> {
    let (path, range) = text.rsplit_once(':')?;
    let (start, end) = range.split_once('-')?;
    let (line, column) = start.split_once('.')?;
    let (last, finish) = end.split_once('.')?;
    column.parse::<u32>().ok()?;
    last.parse::<u32>().ok()?;
    finish.parse::<u32>().ok()?;
    let line = line.parse::<u32>().ok()?;
    (line > 0).then_some((path, line))
}

fn clean_message(message: &str, root: &str) -> String {
    let message = message.replace('\\', "/").replace(&format!("{root}/"), "");
    if message.contains(root)
        || message.contains(":/")
        || message
            .split([' ', '\'', '"', '`', '(', '[', '=', ':'])
            .any(|s| s.starts_with('/'))
    {
        return "luau-analyze reported an error (path omitted)".to_owned();
    }
    message
}

pub(super) fn parse(
    output: &str,
    stage: &Path,
    maps: &BTreeMap<&str, LineMap>,
) -> Vec<ScriptDiagnostic> {
    let root = stage.to_string_lossy().replace('\\', "/");
    let mut found = Vec::new();
    for line in output.lines() {
        let Some((prefix, message)) = line.trim().split_once(": ") else {
            continue;
        };
        let Some((path, number)) = location(prefix) else {
            continue;
        };
        // Lints (notably LocalUnused for the injected local) aren't type errors.
        let Some((kind, _)) = message.split_once(':') else {
            continue;
        };
        if !kind.ends_with("Error") {
            continue;
        }
        let path = path.replace('\\', "/");
        let relative = path.strip_prefix(&format!("{root}/")).unwrap_or(&path);
        let file = relative.strip_prefix("./").unwrap_or(relative);
        let Some(map) = maps.get(file) else {
            found.push(failure(
                "scripts",
                "luau-analyze error in an unmapped module",
            ));
            continue;
        };
        let mut diagnostic = failure(file, &clean_message(message, &root));
        if let Some(original) = map.original(number) {
            diagnostic.line = original;
        } else {
            diagnostic.message = format!("mp API declaration: {}", diagnostic.message);
        }
        found.push(diagnostic);
    }
    found.sort_by(|a, b| (&a.file, a.line, &a.message).cmp(&(&b.file, b.line, &b.message)));
    found
}
