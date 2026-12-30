//! Deterministic localization `StringTable`, CLDR Arabic plurals, and pseudolocalization.

use std::collections::BTreeMap;

use serde_json::Value;

/// CLDR plural category used for locale-aware message selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum PluralCategory {
    /// Zero form (e.g. Arabic `n == 0`).
    Zero,
    /// Singular form (`n == 1`).
    One,
    /// Dual form (e.g. Arabic `n == 2`).
    Two,
    /// Few form (e.g. Arabic `n % 100 in 3..=10`).
    Few,
    /// Many form (e.g. Arabic `n % 100 in 11..=99`).
    Many,
    /// Default fallback category.
    Other,
}

impl PluralCategory {
    fn from_key(key: &str) -> Option<Self> {
        match key {
            "zero" => Some(Self::Zero),
            "one" => Some(Self::One),
            "two" => Some(Self::Two),
            "few" => Some(Self::Few),
            "many" => Some(Self::Many),
            "other" => Some(Self::Other),
            _ => None,
        }
    }
}

/// Compute the CLDR plural category for `locale` and integer `count`.
///
/// Implements exact CLDR rules for Arabic (`"ar"` / `"ar-*"`) and standard
/// singular/other rules for English and default locales.
pub fn plural_category(locale: &str, count: u64) -> PluralCategory {
    let lower = locale.to_ascii_lowercase();
    if lower == "ar" || lower.starts_with("ar-") || lower.starts_with("ar_") {
        match count {
            0 => PluralCategory::Zero,
            1 => PluralCategory::One,
            2 => PluralCategory::Two,
            n => match n % 100 {
                3..=10 => PluralCategory::Few,
                11..=99 => PluralCategory::Many,
                _ => PluralCategory::Other,
            },
        }
    } else if count == 1 {
        PluralCategory::One
    } else {
        PluralCategory::Other
    }
}

/// Deterministic `BTreeMap`-backed localization table with plural support.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StringTable {
    locale: String,
    entries: BTreeMap<String, String>,
    plurals: BTreeMap<(String, PluralCategory), String>,
}

impl StringTable {
    /// Parse a JSON object mapping string keys to either string values or
    /// plural objects (`{ "zero": "...", "one": "...", "other": "..." }`).
    pub fn from_json(locale: impl Into<String>, json_str: &str) -> Result<Self, String> {
        let value: Value = serde_json::from_str(json_str).map_err(|e| e.to_string())?;
        let obj = value
            .as_object()
            .ok_or_else(|| "locale table JSON must be an object".to_string())?;
        let mut entries = BTreeMap::new();
        let mut plurals = BTreeMap::new();
        for (k, v) in obj {
            match v {
                Value::String(s) => {
                    entries.insert(k.clone(), s.clone());
                }
                Value::Object(map) => {
                    for (cat_name, cat_val) in map {
                        let cat = PluralCategory::from_key(cat_name).ok_or_else(|| {
                            format!("unknown plural category `{cat_name}` for key `{k}`")
                        })?;
                        let text = cat_val.as_str().ok_or_else(|| {
                            format!("plural value for `{k}.{cat_name}` must be a string")
                        })?;
                        plurals.insert((k.clone(), cat), text.to_string());
                    }
                }
                _ => {
                    return Err(format!(
                        "locale value for key `{k}` must be a string or plural object"
                    ));
                }
            }
        }
        Ok(Self {
            locale: locale.into(),
            entries,
            plurals,
        })
    }

    /// Locale identifier (e.g. `"en"`, `"ar"`).
    pub fn locale(&self) -> &str {
        &self.locale
    }

    /// Look up a flat translation key, returning `key` verbatim on miss.
    pub fn tr<'a>(&'a self, key: &'a str) -> &'a str {
        self.entries.get(key).map(String::as_str).unwrap_or(key)
    }

    /// Look up a pluralized translation key for `count`, falling back to `Other`
    /// and then to `key` verbatim on miss.
    pub fn tr_plural<'a>(&'a self, key: &'a str, count: u64) -> &'a str {
        let cat = plural_category(&self.locale, count);
        let key_owned = key.to_string();
        if let Some(s) = self.plurals.get(&(key_owned.clone(), cat)) {
            return s.as_str();
        }
        if let Some(s) = self.plurals.get(&(key_owned, PluralCategory::Other)) {
            return s.as_str();
        }
        self.tr(key)
    }

    /// Return sorted keys present in `reference` that are missing from `self`.
    pub fn missing_keys(&self, reference: &StringTable) -> Vec<String> {
        let mut missing = Vec::new();
        for k in reference.entries.keys() {
            if !self.entries.contains_key(k) {
                missing.push(k.clone());
            }
        }
        for (k, cat) in reference.plurals.keys() {
            if !self.plurals.contains_key(&(k.clone(), *cat)) && !missing.contains(k) {
                missing.push(k.clone());
            }
        }
        missing.sort();
        missing
    }
}

/// Deterministically expand ASCII text into accented pseudo-localized form
/// (~35% longer, wrapped in `[` ... `]`) while keeping `{placeholder}` tokens intact.
pub fn pseudolocalize(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + input.len() / 2 + 4);
    out.push('[');
    let mut in_placeholder = false;
    let mut plain_count = 0usize;
    for ch in input.chars() {
        if ch == '{' {
            in_placeholder = true;
            out.push(ch);
            continue;
        }
        if ch == '}' {
            in_placeholder = false;
            out.push(ch);
            continue;
        }
        if in_placeholder {
            out.push(ch);
            continue;
        }
        let mapped = match ch {
            'a' => 'á',
            'e' => 'é',
            'i' => 'í',
            'o' => 'ó',
            'u' => 'ú',
            'A' => 'Á',
            'E' => 'É',
            'I' => 'Í',
            'O' => 'Ó',
            'U' => 'Ú',
            'c' => 'ç',
            'n' => 'ñ',
            other => other,
        };
        out.push(mapped);
        plain_count += 1;
    }
    let extra = (plain_count * 35) / 100;
    for i in 0..extra {
        out.push(if i % 2 == 0 { '·' } else { '!' });
    }
    out.push(']');
    out
}

#[cfg(test)]
#[path = "locale_tests.rs"]
mod locale_tests;
