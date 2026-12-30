//! Lenient target discovery lets edits repair schema-invalid JSON documents.
use std::collections::BTreeSet;

use serde_json::Value;

pub(super) fn resolve_target(document: &Value, target: &str) -> Result<Vec<String>, String> {
    let target = target.trim();
    if target.starts_with('/') {
        return mp_tools::scene_patch::parse_pointer(target);
    }
    let normalized: String = target
        .chars()
        .map(|ch| if ch.is_whitespace() { '.' } else { ch })
        .collect();
    let segments: Vec<String> = normalized
        .split(['.', '/'])
        .filter(|part| !part.is_empty())
        .map(str::to_owned)
        .collect();
    if segments.is_empty() {
        return Err("empty scene set target".to_owned());
    }
    if segments[0] == "@scene" {
        let rest = &segments[1..];
        if rest == ["background"] {
            return Ok(vec!["canvas".to_owned(), "background".to_owned()]);
        }
        return Ok(rest.to_vec());
    }
    const ENTITY_FIELDS: [&str; 3] = ["id", "name", "components"];
    if let Some(index) = resolve_entity(document, &segments[0])? {
        let mut tokens = vec!["root_entities".to_owned(), index.to_string()];
        if let Some(first) = segments.get(1)
            && !ENTITY_FIELDS.contains(&first.as_str())
        {
            tokens.push("components".to_owned());
        }
        tokens.extend(segments[1..].iter().cloned());
        return Ok(tokens);
    }
    const SCENE_FIELDS: [&str; 12] = [
        "canvas",
        "name",
        "version",
        "demo_motion",
        "ui",
        "tweens",
        "transitions",
        "particle_emitters",
        "flipbooks",
        "prefabs",
        "instances",
        "root_entities",
    ];
    if SCENE_FIELDS.contains(&segments[0].as_str()) {
        return Ok(segments);
    }
    Err(format!(
        "no entity named or with id `{}` (and `{}` is not a scene field)",
        segments[0], segments[0]
    ))
}

fn resolve_entity(document: &Value, selector: &str) -> Result<Option<usize>, String> {
    let Some(entities) = document["root_entities"].as_array() else {
        return Ok(None);
    };
    // Same missing-ID assignment as mp_schema::assign_ids, without requiring
    // component deserialization. Invalid authored IDs require a JSON pointer.
    let used: BTreeSet<u64> = entities.iter().filter_map(|e| e["id"].as_u64()).collect();
    let mut next = 1_u64;
    let ids: Vec<Option<u64>> = entities
        .iter()
        .map(|entity| {
            if !entity["id"].is_null() {
                return entity["id"].as_u64();
            }
            while used.contains(&next) {
                next = next.saturating_add(1);
            }
            let id = next;
            next = next.saturating_add(1);
            Some(id)
        })
        .collect();
    let by_id = |id| {
        let matches: Vec<_> = ids
            .iter()
            .enumerate()
            .filter(|(_, candidate)| **candidate == Some(id))
            .map(|(index, _)| index)
            .collect();
        if matches.len() > 1 {
            Err(format!("entity id `{id}` is ambiguous"))
        } else {
            Ok(matches.first().copied())
        }
    };
    if let Some(id_text) = selector.strip_prefix('#') {
        let id: u64 = id_text
            .parse()
            .map_err(|_| format!("invalid entity id `#{id_text}`"))?;
        return by_id(id);
    }
    let named: Vec<_> = entities
        .iter()
        .enumerate()
        .filter(|(_, entity)| entity["name"].as_str() == Some(selector))
        .map(|(index, _)| index)
        .collect();
    if named.len() > 1 {
        return Err(format!(
            "entity name `{selector}` is ambiguous ({} matches)",
            named.len()
        ));
    }
    if let Some(index) = named.first() {
        return Ok(Some(*index));
    }
    if let Ok(id) = selector.parse::<u64>() {
        return by_id(id);
    }
    Ok(None)
}

pub(super) fn tokens_to_pointer(tokens: &[String]) -> String {
    let mut pointer = String::new();
    for token in tokens {
        pointer.push('/');
        pointer.push_str(&token.replace('~', "~0").replace('/', "~1"));
    }
    pointer
}
