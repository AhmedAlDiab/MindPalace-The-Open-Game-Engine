//! Android Gradle heap parsing and low-memory build flag helpers.

use crate::CliError;

const MIN_HEAP_MIB: u64 = 512;
const MAX_HEAP_MIB: u64 = 8 * 1024;
const LOW_MEMORY_DEFAULT_HEAP: &str = "1g";

/// Validate a `--gradle-heap <SIZE>` string (`[0-9]+[mMgG]`, `512m..=8g`).
///
/// Returns the normalized lowercase suffix string (e.g. `1g`, `768m`) or a
/// validation error (exit 1) when out of range or malformed.
pub(crate) fn parse_gradle_heap(raw: &str) -> Result<String, CliError> {
    let trimmed = raw.trim();
    if trimmed.len() < 2 {
        return Err(CliError::validation(format!(
            "invalid --gradle-heap value `{raw}`: expected <digits><m|g> within 512m..=8g"
        )));
    }
    let (digits, unit) = trimmed.split_at(trimmed.len() - 1);
    if !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err(CliError::validation(format!(
            "invalid --gradle-heap value `{raw}`: expected <digits><m|g> within 512m..=8g"
        )));
    }
    let value: u64 = digits.parse().map_err(|_| {
        CliError::validation(format!(
            "invalid --gradle-heap value `{raw}`: numeric overflow"
        ))
    })?;
    let (mib, unit_ch) = match unit {
        "m" | "M" => (value, 'm'),
        "g" | "G" => (
            value.checked_mul(1024).ok_or_else(|| {
                CliError::validation(format!(
                    "invalid --gradle-heap value `{raw}`: numeric overflow"
                ))
            })?,
            'g',
        ),
        _ => {
            return Err(CliError::validation(format!(
                "invalid --gradle-heap value `{raw}`: expected unit `m` or `g` within 512m..=8g"
            )));
        }
    };
    if !(MIN_HEAP_MIB..=MAX_HEAP_MIB).contains(&mib) {
        return Err(CliError::validation(format!(
            "invalid --gradle-heap value `{raw}`: must be within 512m..=8g"
        )));
    }
    Ok(format!("{value}{unit_ch}"))
}

/// Resolve the optional `-Dorg.gradle.jvmargs=-Xmx<SIZE>` flag for Gradle.
pub(crate) fn resolve_gradle_jvm_arg(
    low_memory: bool,
    gradle_heap: Option<&str>,
) -> Result<Option<String>, CliError> {
    let heap = match (low_memory, gradle_heap) {
        (_, Some(raw)) => Some(parse_gradle_heap(raw)?),
        (true, None) => Some(LOW_MEMORY_DEFAULT_HEAP.to_owned()),
        (false, None) => None,
    };
    Ok(heap.map(|size| format!("-Dorg.gradle.jvmargs=-Xmx{size}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_gradle_heap_sizes() {
        assert_eq!(parse_gradle_heap("512m").unwrap(), "512m");
        assert_eq!(parse_gradle_heap("1g").unwrap(), "1g");
        assert_eq!(parse_gradle_heap("2G").unwrap(), "2g");
        assert_eq!(parse_gradle_heap("8192M").unwrap(), "8192m");
        assert_eq!(parse_gradle_heap("8g").unwrap(), "8g");
    }

    #[test]
    fn rejects_invalid_gradle_heap_sizes() {
        for bad in ["", "m", "256m", "511m", "8193m", "9g", "16g", "1k", "abc"] {
            let err = parse_gradle_heap(bad).expect_err(bad);
            assert_eq!(err.code, 1, "expected exit 1 for `{bad}`");
        }
    }

    #[test]
    fn resolves_low_memory_and_explicit_heap_args() {
        assert_eq!(resolve_gradle_jvm_arg(false, None).unwrap(), None);
        assert_eq!(
            resolve_gradle_jvm_arg(true, None).unwrap().as_deref(),
            Some("-Dorg.gradle.jvmargs=-Xmx1g")
        );
        assert_eq!(
            resolve_gradle_jvm_arg(true, Some("2G")).unwrap().as_deref(),
            Some("-Dorg.gradle.jvmargs=-Xmx2g")
        );
    }
}
