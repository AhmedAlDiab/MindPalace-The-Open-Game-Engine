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
/// Unlike `Path::canonicalize`, this also works for APK asset paths. `.` and
/// `..` components are normalized lexically and separators become `/`.
/// Absolute references (used by host tools during asset bake/snapshot) keep
/// their drive/root prefix; only the lexical parent traversal is clamped.
pub fn normalize_asset_path(base: &Path, reference: &str) -> PathBuf {
    let candidate = Path::new(reference);
    let joined = if candidate.is_absolute() {
        candidate.to_path_buf()
    } else {
        base.join(candidate)
    };
    let mut root = PathBuf::new();
    let mut parts: Vec<String> = Vec::new();
    for component in joined.components() {
        use std::path::Component;
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                parts.pop();
            }
            Component::Normal(part) => parts.push(part.to_string_lossy().replace('\\', "/")),
            Component::RootDir => root.push(std::path::MAIN_SEPARATOR_STR),
            Component::Prefix(prefix) => root.push(prefix.as_os_str()),
        }
    }
    let mut normalized = root;
    for part in parts {
        normalized.push(part);
    }
    normalized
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
