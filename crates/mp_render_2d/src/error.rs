//! Runtime asset errors.
//!
//! These are deliberately plain strings: they are produced by the raw
//! `.atlas.json` / `.msdf.json` loaders that run on Android, where no PNG
//! decoder or font parser is available. The host-side `mp bake` tools catch
//! the same problems earlier with structured validation errors.

use std::fmt;

#[derive(Clone, Debug, PartialEq, Eq)]
/// Asset error enumeration.
pub enum AssetError {
    /// The metadata or raw image file could not be read.
    Io(String),
    /// The JSON metadata did not parse.
    Json(String),
    /// The raw texture dimensions are invalid or disagree with the file size.
    Dimensions(String),
    /// A named atlas frame does not exist.
    MissingFrame(String),
    /// A character is not present in the MSDF font.
    MissingGlyph(char),
    /// The GPU texture could not be created.
    Texture(String),
}

impl fmt::Display for AssetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AssetError::Io(message) => write!(f, "{message}"),
            AssetError::Json(message) => write!(f, "invalid asset JSON: {message}"),
            AssetError::Dimensions(message) => write!(f, "invalid texture: {message}"),
            AssetError::MissingFrame(name) => write!(f, "atlas frame `{name}` does not exist"),
            AssetError::MissingGlyph(ch) => write!(f, "font has no glyph for `{ch}`"),
            AssetError::Texture(message) => write!(f, "GPU texture creation failed: {message}"),
        }
    }
}

impl std::error::Error for AssetError {}
