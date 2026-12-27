//! Pointer traversal and exact numeric helpers for scene_patch.
use serde_json::{Number, Value};

/// Structured failure context for an invalid or missing RFC 6901 pointer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PointerDiagnosis {
    /// Failed pointer.
    pub failed_pointer: String,
    /// Nearest valid pointer.
    pub nearest_valid_pointer: String,
    /// Failed token.
    pub failed_token: String,
    /// Available keys.
    pub available_keys: Vec<String>,
    /// Array length.
    pub array_len: Option<usize>,
}

/// Walk `pointer` against `document` and return the deepest valid prefix plus
/// the keys (for objects) or length (for arrays) that actually exist there.
pub fn diagnose_pointer(document: &Value, pointer: &str) -> PointerDiagnosis {
    let tokens: Vec<String> = if pointer.is_empty() || !pointer.starts_with('/') {
        return PointerDiagnosis {
            failed_pointer: pointer.to_owned(),
            nearest_valid_pointer: String::new(),
            failed_token: pointer.to_owned(),
            available_keys: object_keys(document),
            array_len: document.as_array().map(Vec::len),
        };
    } else {
        pointer
            .split('/')
            .skip(1)
            .map(|t| unescape_token(t).unwrap_or_else(|_| t.to_owned()))
            .collect()
    };
    let mut current = document;
    let mut valid_prefix: Vec<&str> = Vec::new();
    for token in &tokens {
        let next = match current {
            Value::Object(map) => map.get(token),
            Value::Array(items) => parse_index(token).ok().and_then(|i| items.get(i)),
            _ => None,
        };
        match next {
            Some(child) => {
                valid_prefix.push(token.as_str());
                current = child;
            }
            None => {
                let nearest = if valid_prefix.is_empty() {
                    String::new()
                } else {
                    format!(
                        "/{}",
                        valid_prefix
                            .iter()
                            .map(|t| t.replace('~', "~0").replace('/', "~1"))
                            .collect::<Vec<_>>()
                            .join("/")
                    )
                };
                return PointerDiagnosis {
                    failed_pointer: pointer.to_owned(),
                    nearest_valid_pointer: nearest,
                    failed_token: token.clone(),
                    available_keys: object_keys(current),
                    array_len: current.as_array().map(Vec::len),
                };
            }
        }
    }
    PointerDiagnosis {
        failed_pointer: pointer.to_owned(),
        nearest_valid_pointer: pointer.to_owned(),
        failed_token: String::new(),
        available_keys: object_keys(current),
        array_len: current.as_array().map(Vec::len),
    }
}

fn object_keys(value: &Value) -> Vec<String> {
    let Some(map) = value.as_object() else {
        return Vec::new();
    };
    let mut keys: Vec<String> = map.keys().cloned().collect();
    keys.sort_unstable();
    keys
}

pub(super) fn get_ref<'a>(document: &'a Value, tokens: &[String]) -> Result<&'a Value, String> {
    let mut current = document;
    for token in tokens {
        current = match current {
            Value::Object(map) => map
                .get(token)
                .ok_or_else(|| format!("path does not exist at `{token}`"))?,
            Value::Array(items) => {
                let index = parse_index(token)?;
                items
                    .get(index)
                    .ok_or_else(|| format!("array index {index} out of bounds"))?
            }
            _ => return Err(format!("cannot descend into scalar at `{token}`")),
        };
    }
    Ok(current)
}

pub(super) fn get_mut<'a>(
    document: &'a mut Value,
    tokens: &[String],
) -> Result<&'a mut Value, String> {
    let mut current = document;
    for token in tokens {
        current = match current {
            Value::Object(map) => map
                .get_mut(token)
                .ok_or_else(|| format!("path does not exist at `{token}`"))?,
            Value::Array(items) => {
                let index = parse_index(token)?;
                items
                    .get_mut(index)
                    .ok_or_else(|| format!("array index {index} out of bounds"))?
            }
            _ => return Err(format!("cannot descend into scalar at `{token}`")),
        };
    }
    Ok(current)
}

pub(super) fn parse_index(token: &str) -> Result<usize, String> {
    if token.is_empty() || !token.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(format!("invalid array index `{token}`"));
    }
    if token.len() > 1 && token.starts_with('0') {
        return Err(format!("array index `{token}` has a leading zero"));
    }
    token
        .parse::<usize>()
        .map_err(|_| format!("array index `{token}` is too large"))
}

pub(super) fn unescape_token(token: &str) -> Result<String, String> {
    let mut out = String::with_capacity(token.len());
    let mut chars = token.chars();
    while let Some(ch) = chars.next() {
        if ch != '~' {
            out.push(ch);
            continue;
        }
        match chars.next() {
            Some('0') => out.push('~'),
            Some('1') => out.push('/'),
            _ => return Err(format!("invalid escape in pointer token `{token}`")),
        }
    }
    Ok(out)
}

pub(super) fn numbers_equal(left: &Number, right: &Number) -> bool {
    canonical_decimal(&left.to_string()) == canonical_decimal(&right.to_string())
}

/// Canonical `(negative, digits, exponent)` form: value = digits × 10^exp,
/// with trailing zeros folded into the exponent. Zero is `(false, "", 0)`.
fn canonical_decimal(text: &str) -> (bool, String, i64) {
    let (negative, unsigned) = match text.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, text),
    };
    let (mantissa, exponent) = match unsigned.split_once(['e', 'E']) {
        Some((mantissa, exp)) => (mantissa, exp.parse::<i64>().unwrap_or(0)),
        None => (unsigned, 0),
    };
    let (int_part, frac_part) = match mantissa.split_once('.') {
        Some((int, frac)) => (int, frac),
        None => (mantissa, ""),
    };
    let mut digits: String = int_part.chars().chain(frac_part.chars()).collect();
    let mut exp = exponent - frac_part.len() as i64;
    while digits.starts_with('0') {
        digits.remove(0);
    }
    while digits.ends_with('0') && digits.len() > 1 {
        digits.pop();
        exp += 1;
    }
    if digits.is_empty() || digits == "0" {
        return (false, String::new(), 0);
    }
    (negative, digits, exp)
}
