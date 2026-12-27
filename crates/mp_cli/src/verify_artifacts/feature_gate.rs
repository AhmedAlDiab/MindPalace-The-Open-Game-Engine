//! Fail-closed DEX, manifest (UTF-8 & UTF-16LE), and native feature-gating scan.

use std::collections::BTreeSet;

/// Ported from `scripts/verify-feature-gating.ps1`.
pub const DEX_MARKERS: &[(&str, &[&str])] = &[
    ("admob", &["com/google/android/gms/ads/internal"]),
    ("levelplay", &["com/unity3d/mediation"]),
    ("billing", &["com/android/billingclient"]),
    ("playgames", &["com/google/android/gms/games"]),
    (
        "ump",
        &[
            "com/google/android/ump/ConsentInformation",
            "com.google.android.ump.ConsentInformation",
        ],
    ),
];

/// Manifest string-pool markers (checked as both ASCII/UTF-8 and UTF-16LE).
pub const MANIFEST_MARKERS: &[(&str, &[&str])] = &[
    ("admob", &["com.google.android.gms.ads.APPLICATION_ID"]),
    (
        "levelplay",
        &[
            "com.ironsource.lifecycle.LevelPlayActivityProvider",
            "com.ironsource.lifecycle.LevelPlayActivityLifecycleProvider",
            "com.ironsource.sdk.ApplicationKey",
        ],
    ),
    ("billing", &["com.android.vending.BILLING"]),
    ("playgames", &["com.google.android.gms.games.APP_ID"]),
];

/// Native scripting markers inside `.so` files.
pub const SCRIPTING_MARKERS: &[&str] = &["luau_", "mlua_", "lua_newstate"];

fn contains_bytes(haystack: &[u8], needle: &[u8]) -> bool {
    !needle.is_empty() && haystack.windows(needle.len()).any(|w| w == needle)
}

fn contains_ascii_or_utf16le(haystack: &[u8], marker: &str) -> bool {
    if contains_bytes(haystack, marker.as_bytes()) {
        return true;
    }
    let mut utf16 = Vec::with_capacity(marker.len() * 2);
    for b in marker.bytes() {
        utf16.push(b);
        utf16.push(0);
    }
    contains_bytes(haystack, &utf16)
}

/// Evaluate collected DEX, manifest, and native bytes against `expect`.
pub fn evaluate_feature_gate(
    dex_bytes: &[u8],
    manifest_bytes: &[u8],
    native_bytes: &[u8],
    expect: &str,
) -> Result<(Vec<String>, bool), String> {
    if dex_bytes.is_empty() {
        return Err("no classes*.dex bytes found (fail-closed)".to_owned());
    }
    if manifest_bytes.is_empty() {
        return Err("no AndroidManifest.xml bytes found (fail-closed)".to_owned());
    }

    let mut detected = BTreeSet::new();
    for (feature, markers) in DEX_MARKERS {
        if markers
            .iter()
            .any(|m| contains_bytes(dex_bytes, m.as_bytes()))
        {
            detected.insert((*feature).to_owned());
        }
    }
    for (feature, markers) in MANIFEST_MARKERS {
        if markers
            .iter()
            .any(|m| contains_ascii_or_utf16le(manifest_bytes, m))
        {
            detected.insert((*feature).to_owned());
        }
    }
    if SCRIPTING_MARKERS
        .iter()
        .any(|m| contains_bytes(native_bytes, m.as_bytes()))
    {
        detected.insert("scripting".to_owned());
    }

    let passed = if expect == "none" {
        detected.is_empty()
    } else {
        let has_expected = detected.contains(expect);
        let ump_ok = if expect == "admob" || expect == "levelplay" {
            detected.contains("ump")
        } else {
            true
        };
        let no_extras = detected.iter().all(|k| {
            k == expect
                || k == "scripting"
                || (k == "ump" && (expect == "admob" || expect == "levelplay"))
        });
        has_expected && ump_ok && no_extras
    };
    Ok((detected.into_iter().collect(), passed))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fails_closed_on_empty_dex_or_manifest() {
        assert!(evaluate_feature_gate(b"", b"xml", b"", "none").is_err());
        assert!(evaluate_feature_gate(b"dex", b"", b"", "none").is_err());
    }

    #[test]
    fn detects_utf16le_manifest_and_native_scripting_markers() {
        let mut utf16 = Vec::new();
        for b in b"com.android.vending.BILLING" {
            utf16.push(*b);
            utf16.push(0);
        }
        let (found, ok) =
            evaluate_feature_gate(b"clean dex", &utf16, b"luau_open", "none").unwrap();
        assert!(!ok);
        assert_eq!(found, vec!["billing", "scripting"]);
    }

    #[test]
    fn allows_scripting_alongside_expected_sdk() {
        let mut utf16 = Vec::new();
        for b in b"com.android.vending.BILLING" {
            utf16.push(*b);
            utf16.push(0);
        }
        let (found, ok) =
            evaluate_feature_gate(b"clean dex", &utf16, b"luau_open", "billing").unwrap();
        assert!(ok, "scripting must be allowed alongside billing: {found:?}");
        assert_eq!(found, vec!["billing", "scripting"]);
    }
}
