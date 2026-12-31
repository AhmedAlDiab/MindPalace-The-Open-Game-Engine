//! Unicode preset definitions and deterministic charset extraction for `mp bake font`.

use std::collections::BTreeSet;
use std::io::Read;
use std::path::Path;

use crate::bake::ascii_charset;

/// Maximum UTF-8 file size accepted by `--chars-file` (`4 MiB`).
pub const MAX_CHARS_FILE_BYTES: usize = 4 * 1024 * 1024;
/// Maximum unique Unicode scalars allowed in one baked font charset.
pub const MAX_CHARSET_LEN: usize = 4_096;

/// Named Unicode charset presets supported by `mp bake font --preset`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CharsetPreset {
    /// Ascii variant.
    Ascii,
    /// Latin1 variant.
    Latin1,
    /// Cyrillic variant.
    Cyrillic,
    /// Arabic forms variant.
    ArabicForms,
}

impl CharsetPreset {
    /// Parse a CLI preset name.
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "ascii" => Ok(Self::Ascii),
            "latin1" => Ok(Self::Latin1),
            "cyrillic" => Ok(Self::Cyrillic),
            "arabic-forms" => Ok(Self::ArabicForms),
            other => Err(format!(
                "unknown charset preset '{other}'; expected ascii, latin1, cyrillic, or arabic-forms"
            )),
        }
    }

    /// Expand this preset into sorted unique Unicode scalars.
    pub fn chars(self) -> Vec<char> {
        let mut set: BTreeSet<char> = ascii_charset().into_iter().collect();
        match self {
            Self::Ascii => {}
            Self::Latin1 => {
                for cp in 0x00A0u32..=0x00FF {
                    if let Some(ch) = char::from_u32(cp) {
                        set.insert(ch);
                    }
                }
            }
            Self::Cyrillic => {
                for cp in 0x0400u32..=0x04FF {
                    if let Some(ch) = char::from_u32(cp) {
                        set.insert(ch);
                    }
                }
            }
            Self::ArabicForms => {
                for cp in (0x0600u32..=0x06FF).chain(0xFE70u32..=0xFEFF) {
                    if let Some(ch) = char::from_u32(cp) {
                        set.insert(ch);
                    }
                }
            }
        }
        set.into_iter().collect()
    }
}

/// Extract sorted unique printable Unicode scalars from UTF-8 text.
///
/// Control characters are stripped except `' '` (`U+0020`).
pub fn extract_chars_from_text(text: &str) -> Result<Vec<char>, String> {
    let mut set = BTreeSet::new();
    for ch in text.chars() {
        if ch == ' ' || !ch.is_control() {
            set.insert(ch);
            if set.len() > MAX_CHARSET_LEN {
                return Err(format!(
                    "extracted charset exceeds limit of {MAX_CHARSET_LEN} unique characters"
                ));
            }
        }
    }
    Ok(set.into_iter().collect())
}

/// Read a UTF-8 `--chars-file` (absolute or relative to `root`) and extract its unique scalars.
pub fn extract_chars_from_file(root: &Path, path_arg: &str) -> Result<Vec<char>, String> {
    let candidate = Path::new(path_arg);
    let resolved = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        root.join(candidate)
    };
    let meta = std::fs::metadata(&resolved)
        .map_err(|err| format!("could not stat '{path_arg}': {err}"))?;
    if meta.len() > MAX_CHARS_FILE_BYTES as u64 {
        return Err(format!(
            "--chars-file '{path_arg}' ({} B) exceeds limit of {MAX_CHARS_FILE_BYTES} B",
            meta.len()
        ));
    }
    let file = std::fs::File::open(&resolved)
        .map_err(|err| format!("could not read UTF-8 '{path_arg}': {err}"))?;
    let mut bytes = Vec::new();
    file.take(MAX_CHARS_FILE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|err| format!("could not read UTF-8 '{path_arg}': {err}"))?;
    if bytes.len() > MAX_CHARS_FILE_BYTES {
        return Err(format!(
            "--chars-file '{path_arg}' ({} B) exceeds limit of {MAX_CHARS_FILE_BYTES} B",
            bytes.len()
        ));
    }
    let text = String::from_utf8(bytes).map_err(|_| {
        format!("could not read UTF-8 '{path_arg}': stream did not contain valid UTF-8")
    })?;
    extract_chars_from_text(&text)
}

/// Merge an optional preset, optional file scalars, and literal `--charset` string.
///
/// When both `preset` and `file_chars` are `None` and `charset_arg` is either
/// `"ascii"` or empty, returns [`ascii_charset()`] verbatim for 100% backward
/// compatibility. In all other cases the result is the sorted unique union of
/// the preset, the file scalars, and either printable ASCII (for the `ascii`
/// literal) or the literal's control-stripped scalars.
pub fn merge_charsets(
    preset: Option<CharsetPreset>,
    file_chars: Option<&[char]>,
    charset_arg: &str,
) -> Result<Vec<char>, String> {
    if preset.is_none()
        && file_chars.is_none()
        && (charset_arg == "ascii" || charset_arg.is_empty())
    {
        return Ok(ascii_charset());
    }
    let mut set = BTreeSet::new();
    if let Some(p) = preset {
        set.extend(p.chars());
    }
    if let Some(extra) = file_chars {
        set.extend(extra.iter().copied());
    }
    if charset_arg == "ascii" {
        set.extend(ascii_charset());
    } else {
        set.extend(extract_chars_from_text(charset_arg)?);
    }
    if set.is_empty() {
        return Err("resolved font charset is empty".to_owned());
    }
    if set.len() > MAX_CHARSET_LEN {
        return Err(format!(
            "resolved font charset ({}) exceeds limit of {MAX_CHARSET_LEN} characters",
            set.len()
        ));
    }
    Ok(set.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_have_expected_counts_and_sort_order() {
        assert_eq!(CharsetPreset::parse("ascii").unwrap().chars().len(), 95);
        assert_eq!(CharsetPreset::parse("latin1").unwrap().chars().len(), 191);
        assert_eq!(CharsetPreset::parse("cyrillic").unwrap().chars().len(), 351);
        assert_eq!(
            CharsetPreset::parse("arabic-forms").unwrap().chars().len(),
            495
        );
        assert!(CharsetPreset::parse("unknown").is_err());
    }

    #[test]
    fn extract_strips_controls_deduplicates_and_sorts() {
        let chars = extract_chars_from_text("b\na\tc b é\r ").unwrap();
        assert_eq!(chars, vec![' ', 'a', 'b', 'c', 'é']);
    }

    #[test]
    fn ascii_preset_matches_legacy_default() {
        assert_eq!(
            CharsetPreset::parse("ascii").unwrap().chars(),
            ascii_charset()
        );
    }

    #[test]
    fn merge_keeps_default_ascii_compatible() {
        assert_eq!(
            merge_charsets(None, None, "ascii").unwrap(),
            ascii_charset()
        );
        assert_eq!(merge_charsets(None, None, "").unwrap(), ascii_charset());
        let merged =
            merge_charsets(Some(CharsetPreset::Ascii), Some(&['é', 'Ж']), "ascii").unwrap();
        assert!(merged.contains(&'é'));
        assert!(merged.contains(&'Ж'));
        assert!(merged.contains(&'A'));
        // A chars-file alone adds to the default ASCII charset.
        let file_only = merge_charsets(None, Some(&['é']), "ascii").unwrap();
        assert!(file_only.contains(&'A'));
        assert!(file_only.contains(&'é'));
        assert!(file_only.windows(2).all(|pair| pair[0] < pair[1]));
    }

    #[test]
    fn extract_rejects_charset_above_cap() {
        let text: String = (0x100u32..=0x100 + MAX_CHARSET_LEN as u32)
            .filter_map(char::from_u32)
            .collect();
        let error = extract_chars_from_text(&text).unwrap_err();
        assert!(error.contains(&MAX_CHARSET_LEN.to_string()));
    }

    #[test]
    fn extract_chars_from_file_accepts_absolute_path() {
        let dir = std::env::temp_dir().join(format!("mp-chars-abs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("chars.txt");
        std::fs::write(&file, "hello é\n").unwrap();
        let chars = extract_chars_from_file(Path::new("."), file.to_str().unwrap()).unwrap();
        assert!(chars.contains(&'é'));
        assert!(chars.contains(&'h'));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
