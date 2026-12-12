//! Pointer traversal and exact numeric helpers for scene_patch.
use serde_json::{Number, Value};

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
