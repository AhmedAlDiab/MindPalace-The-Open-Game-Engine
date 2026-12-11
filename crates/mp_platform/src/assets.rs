//! Raw asset input shared by host tools, the runtime, and Android.
//!
//! An [`AssetSource`] reads only baked bytes (`.rgba`, `.msdf.rgba`, and JSON).
//! It performs no image decoding or font parsing. The trait contains no GPU
//! types, so deterministic headless simulation can load the same metadata as a
//! device without creating a `wgpu::Device`.

use std::io;
use std::path::{Path, PathBuf};

/// Read-only source of baked asset bytes.
///
/// Implementations must be safe to share between the game and renderer setup
/// code. Calls happen during scene/asset loading, never in the audio callback
/// or fixed-tick hot loop.
pub trait AssetSource: Send + Sync {
    /// Read an entire asset. `path` uses `/` separators on every platform.
    fn read_bytes(&self, path: &Path) -> io::Result<Vec<u8>>;

    /// Read an asset as UTF-8 JSON source.
    fn read_string(&self, path: &Path) -> io::Result<String> {
        let bytes = self.read_bytes(path)?;
        String::from_utf8(bytes).map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    }
}

/// Filesystem-backed source used by the CLI and desktop preview.
#[derive(Clone, Debug)]
pub struct FsAssetSource {
    root: PathBuf,
}

impl FsAssetSource {
    /// Create a source rooted at `root`. Absolute asset paths bypass the root.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Root directory prepended to relative asset paths.
    pub fn root(&self) -> &Path {
        &self.root
    }
}

impl AssetSource for FsAssetSource {
    fn read_bytes(&self, path: &Path) -> io::Result<Vec<u8>> {
        let full = if path.is_absolute() {
            path.to_path_buf()
        } else {
            self.root.join(path)
        };
        std::fs::read(full)
    }
}

/// Join a scene-relative reference without requiring the target to exist.
///
/// Unlike `Path::canonicalize`, this also works for APK asset paths. Both sides
/// are separated on `/` and `\\` first, so a Windows-authored `..\\..\\escape`
/// clamps exactly like `../../escape` on a Unix host. `.` and `..` components
/// are normalized lexically. Absolute references (used by host tools during
/// asset bake/snapshot) keep their drive/root prefix; only the lexical parent
/// traversal is clamped.
pub fn normalize_asset_path(base: &Path, reference: &str) -> PathBuf {
    let base_text = base.to_string_lossy().replace('\\', "/");
    let reference_text = reference.replace('\\', "/");
    let joined = if Path::new(&reference_text).is_absolute() || base_text.is_empty() {
        reference_text
    } else {
        format!("{}/{}", base_text.trim_end_matches('/'), reference_text)
    };

    let mut segments = joined.split('/');
    let mut root = String::new();
    let mut skip = 0usize;
    if joined.starts_with('/') {
        root.push('/');
        // The leading empty segment is the root marker, not a name.
        skip = 1;
    } else if let Some(first) = segments.clone().next()
        && is_drive_prefix(first)
    {
        root.push_str(first);
        root.push('/');
        skip = 1;
    }
    let mut parts: Vec<&str> = Vec::new();
    for part in segments.by_ref().skip(skip) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            name => parts.push(name),
        }
    }
    root.push_str(&parts.join("/"));
    PathBuf::from(root)
}

/// Whether `part` is a Windows drive prefix such as `C:`.
fn is_drive_prefix(part: &str) -> bool {
    let bytes = part.as_bytes();
    bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_collapses_dot_and_parent_segments() {
        assert_eq!(
            normalize_asset_path(Path::new("assets/scenes"), "../textures/./a.rgba"),
            PathBuf::from("assets/textures/a.rgba")
        );
        assert_eq!(
            normalize_asset_path(Path::new("textures"), "..\\fonts\\..\\textures\\b.rgba"),
            PathBuf::from("textures/b.rgba")
        );
        // A leading parent that escapes the root is clamped, never emitted.
        assert_eq!(
            normalize_asset_path(Path::new("scenes"), "../../escape.rgba"),
            PathBuf::from("escape.rgba")
        );
    }

    #[test]
    fn backslash_parent_traversal_clamps_like_a_slash() {
        // Authored on Windows, loaded on any host: never emit a `..` segment.
        assert_eq!(
            normalize_asset_path(Path::new("textures"), "..\\..\\escape.rgba"),
            PathBuf::from("escape.rgba")
        );
        let normalized = normalize_asset_path(Path::new("scenes"), "..\\..\\..\\etc\\passwd.rgba");
        assert_eq!(normalized, PathBuf::from("etc/passwd.rgba"));
        assert!(
            !normalized
                .components()
                .any(|component| component.as_os_str() == ".."),
            "no parent segment may survive: {normalized:?}"
        );
    }

    #[test]
    fn normalize_preserves_absolute_roots() {
        let absolute = std::env::temp_dir()
            .join("textures")
            .join("..")
            .join("font.rgba");
        let normalized = normalize_asset_path(Path::new("ignored"), &absolute.to_string_lossy());
        assert!(normalized.is_absolute());
        assert!(normalized.ends_with("font.rgba"));
    }
}
