//! Compact sorted target inventory for `mp sim --dump-targets`.

use serde_json::{Value, json};

/// Build `{ "widgets": [{ "id", "name" }], "entities": [{ "id", "name" }] }`
/// sorted deterministically by name then id.
pub(crate) fn dump_targets_json(
    scene: &mp_schema::Scene,
    snapshot: &mp_runtime::Snapshot,
) -> Value {
    let mut widgets: Vec<(String, String)> = Vec::new();
    if let Some(ui) = &scene.ui
        && let Ok(ui_val) = serde_json::to_value(ui)
    {
        collect_named_widgets(&ui_val, &mut widgets);
    }
    widgets.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
    widgets.dedup();

    let mut entities: Vec<(u64, String)> = snapshot
        .entities
        .iter()
        .map(|entity| {
            (
                entity.id,
                entity.name.clone().unwrap_or_else(|| entity.id.to_string()),
            )
        })
        .collect();
    entities.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));

    json!({
        "widgets": widgets
            .into_iter()
            .map(|(id, name)| json!({ "id": id, "name": name }))
            .collect::<Vec<_>>(),
        "entities": entities
            .into_iter()
            .map(|(id, name)| json!({ "id": id, "name": name }))
            .collect::<Vec<_>>(),
    })
}

fn collect_named_widgets(value: &Value, out: &mut Vec<(String, String)>) {
    match value {
        Value::Object(map) => {
            if let Some(name) = map.get("name").and_then(Value::as_str)
                && !name.is_empty()
            {
                let id = map.get("id").and_then(Value::as_str).unwrap_or(name);
                out.push((id.to_owned(), name.to_owned()));
            }
            for child in map.values() {
                collect_named_widgets(child, out);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_named_widgets(item, out);
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dump_targets_sorts_named_widgets() {
        let ui = json!({
            "root": {
                "kind": "column",
                "name": "hud",
                "children": [
                    { "kind": "text", "name": "score" },
                    { "kind": "button", "name": "banner", "id": "b1" }
                ]
            }
        });
        let mut widgets = Vec::new();
        collect_named_widgets(&ui, &mut widgets);
        widgets.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        assert_eq!(widgets.len(), 3);
        assert_eq!(widgets[0], ("b1".to_owned(), "banner".to_owned()));
        assert_eq!(widgets[1], ("hud".to_owned(), "hud".to_owned()));
        assert_eq!(widgets[2], ("score".to_owned(), "score".to_owned()));
    }
}
