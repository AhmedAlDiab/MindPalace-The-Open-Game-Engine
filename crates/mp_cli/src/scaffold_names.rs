//! Project naming helpers producing valid Java package ids, Cargo package
//! names, and Rust type identifiers.

/// `com.mindpalace.my_game` style application id.
///
/// Android rejects a `namespace` whose segments are not valid Java
/// identifiers, so hyphens become underscores here (the Cargo package name
/// keeps them).
pub fn app_id(name: &str) -> String {
    let segment: String = name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let segment = segment.trim_matches('_').to_owned();
    let segment = if segment.is_empty() {
        "game".to_owned()
    } else {
        segment
    };
    let segment = if segment.chars().next().is_some_and(|ch| ch.is_ascii_digit()) {
        format!("g{segment}")
    } else {
        segment
    };
    format!("com.mindpalace.{segment}")
}

/// Lower-case, hyphen-separated Cargo/package name.
pub fn package_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = cleaned.trim_matches('-').to_owned();
    if trimmed.is_empty() {
        "game".to_owned()
    } else if needs_prefix(&trimmed) {
        format!("game-{trimmed}")
    } else {
        trimmed
    }
}

/// Directory-name form of the package (used for the `namespace`).
pub fn namespace(name: &str) -> String {
    app_id(name)
}

/// Convert a project display name into a valid UpperCamelCase Rust identifier.
pub(crate) fn ident_for(name: &str) -> String {
    let mut ident = String::new();
    let mut upper = true;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            if upper {
                ident.push(ch.to_ascii_uppercase());
                upper = false;
            } else {
                ident.push(ch);
            }
        } else {
            upper = true;
        }
    }
    if ident.is_empty() {
        "Game".to_owned()
    } else if needs_prefix(&ident) {
        format!("Game{ident}")
    } else {
        ident
    }
}

fn needs_prefix(s: &str) -> bool {
    s.as_bytes()[0].is_ascii_digit()
        || "as break const continue crate else enum extern false fn for if impl in let loop match mod move mut pub ref return self Self static struct super trait true type unsafe use where while async await dyn abstract become box do final macro override priv typeof unsized virtual yield try gen test build deps examples incremental"
            .split_ascii_whitespace()
            .any(|k| k == s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scaffold_names_are_valid_for_java_and_rust() {
        for n in ["123 game", "match", "Self", "---"] {
            assert!(crate::manifest::validate_game_id(&app_id(n)).is_ok());
            assert!(!needs_prefix(&package_name(n)));
            assert!(!needs_prefix(&ident_for(n)));
        }
    }
}
