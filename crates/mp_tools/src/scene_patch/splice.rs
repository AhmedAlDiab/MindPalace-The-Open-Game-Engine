//! Byte-preserving JSON edits; structural changes rewrite only their container.
use std::ops::Range;

use serde_json::Value;

use super::values_equal;

struct Node {
    span: Range<usize>,
    children: Vec<(String, Node)>,
}

/// Render a validated candidate over its original source. Unchanged values,
/// whitespace, key order and line endings are copied verbatim. Added/removed
/// members or array entries reserialize only the smallest affected container.
/// Ambiguous sources (duplicate object keys) fail rather than editing a guess.
pub fn splice_document(source: &str, candidate: &Value) -> Result<String, String> {
    let original: Value = serde_json::from_str(source).map_err(|e| e.to_string())?;
    if values_equal(&original, candidate) {
        return Ok(source.to_owned());
    }
    let mut cursor = 0;
    let node = scan(source, &mut cursor)?;
    let mut edits = Vec::new();
    collect(&original, candidate, &node, &mut edits)?;
    let mut result = String::new();
    let mut start = 0;
    for (span, text) in edits {
        result.push_str(&source[start..span.start]);
        result.push_str(&text);
        start = span.end;
    }
    result.push_str(&source[start..]);
    let rendered: Value = serde_json::from_str(&result).map_err(|e| e.to_string())?;
    if !values_equal(&rendered, candidate) {
        return Err("scene source spans do not match the edited document".to_owned());
    }
    Ok(result)
}

fn collect(
    old: &Value,
    new: &Value,
    node: &Node,
    edits: &mut Vec<(Range<usize>, String)>,
) -> Result<(), String> {
    if values_equal(old, new) {
        return Ok(());
    }
    match (old, new) {
        (Value::Object(a), Value::Object(b))
            if a.len() == b.len() && a.keys().all(|key| b.contains_key(key)) =>
        {
            for (key, child) in &node.children {
                collect(&a[key], &b[key], child, edits)?;
            }
        }
        (Value::Array(a), Value::Array(b)) if a.len() == b.len() => {
            for ((a, b), (_, child)) in a.iter().zip(b).zip(&node.children) {
                collect(a, b, child, edits)?;
            }
        }
        (Value::Array(a), Value::Array(b)) => {
            let prefix = a
                .iter()
                .zip(b)
                .take_while(|(a, b)| values_equal(a, b))
                .count();
            let suffix = a[prefix..]
                .iter()
                .rev()
                .zip(b[prefix..].iter().rev())
                .take_while(|(a, b)| values_equal(a, b))
                .count();
            let start = if prefix == 0 {
                node.span.start + 1
            } else {
                node.children[prefix - 1].1.span.end
            };
            let end = if suffix == 0 {
                node.span.end - 1
            } else {
                node.children[a.len() - suffix].1.span.start
            };
            let mut middle = b[prefix..b.len() - suffix]
                .iter()
                .map(serde_json::to_string)
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?
                .join(",");
            if prefix > 0 && (!middle.is_empty() || suffix > 0) {
                middle.insert(0, ',');
            }
            if suffix > 0 && !b[prefix..b.len() - suffix].is_empty() {
                middle.push(',');
            }
            edits.push((start..end, middle));
        }
        _ => edits.push((
            node.span.clone(),
            serde_json::to_string(new).map_err(|e| e.to_string())?,
        )),
    }
    Ok(())
}

fn whitespace(bytes: &[u8], cursor: &mut usize) {
    while bytes.get(*cursor).is_some_and(u8::is_ascii_whitespace) {
        *cursor += 1;
    }
}

fn string_end(bytes: &[u8], cursor: &mut usize) -> Result<(), String> {
    *cursor += 1;
    while let Some(byte) = bytes.get(*cursor) {
        *cursor += 1;
        match byte {
            b'"' => return Ok(()),
            b'\\' => *cursor += 1,
            _ => {}
        }
    }
    Err("unterminated JSON string".to_owned())
}

fn scan(source: &str, cursor: &mut usize) -> Result<Node, String> {
    let bytes = source.as_bytes();
    whitespace(bytes, cursor);
    let start = *cursor;
    let mut children = Vec::new();
    match bytes.get(*cursor) {
        Some(b'{' | b'[') => {
            let object = bytes[*cursor] == b'{';
            let close = if object { b'}' } else { b']' };
            *cursor += 1;
            whitespace(bytes, cursor);
            while bytes.get(*cursor) != Some(&close) {
                let key = if object {
                    let key_start = *cursor;
                    string_end(bytes, cursor)?;
                    let key: String = serde_json::from_str(&source[key_start..*cursor])
                        .map_err(|e| e.to_string())?;
                    if children.iter().any(|(existing, _)| existing == &key) {
                        return Err(format!("cannot splice duplicate JSON key `{key}`"));
                    }
                    whitespace(bytes, cursor);
                    *cursor += 1; // colon; source was already parsed as JSON
                    key
                } else {
                    children.len().to_string()
                };
                children.push((key, scan(source, cursor)?));
                whitespace(bytes, cursor);
                if bytes.get(*cursor) == Some(&b',') {
                    *cursor += 1;
                    whitespace(bytes, cursor);
                } else {
                    break;
                }
            }
            *cursor += 1;
        }
        Some(b'"') => string_end(bytes, cursor)?,
        Some(_) => {
            while bytes.get(*cursor).is_some_and(|byte| {
                !byte.is_ascii_whitespace() && !matches!(byte, b',' | b'}' | b']')
            }) {
                *cursor += 1;
            }
        }
        None => return Err("missing JSON value".to_owned()),
    }
    Ok(Node {
        span: start..*cursor,
        children,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resizing_arrays_preserves_untouched_element_spans() {
        let source = "[ { \"z\" : 1e0, \"a\" : 2 }, { \"keep\" : [ 3, 4 ] }, { \"tail\" : -0.0 } ]";
        let old: Value = serde_json::from_str(source).unwrap();
        for candidate in [
            serde_json::json!([old[0], old[1], old[2], {"new": 5}]),
            serde_json::json!([old[0], old[2]]),
            serde_json::json!([{"new":5},old[0],old[1],old[2]]),
            serde_json::json!([]),
        ] {
            let result = splice_document(source, &candidate).unwrap();
            if candidate.as_array().unwrap().contains(&old[0]) {
                assert!(result.contains("{ \"z\" : 1e0, \"a\" : 2 }"));
            }
            if candidate.as_array().unwrap().contains(&old[2]) {
                assert!(result.contains("{ \"tail\" : -0.0 }"));
            }
        }
    }
}
