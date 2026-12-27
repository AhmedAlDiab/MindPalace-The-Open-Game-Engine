//! APK-backed baked asset loading through the NDK `AAssetManager`.
//!
//! Assets are streamed directly from the APK and copied once during scene or
//! renderer setup. No extraction, PNG decoding, font parsing, or per-tick file
//! access is performed.
//!
//! Release APKs deflate their assets. `AAsset_getBuffer` (the NDK `buffer()`
//! helper) only works for stored assets and returns an error for every
//! deflated one, so this source intentionally uses `AAsset_read` through
//! [`std::io::Read::read_exact`]. Keeping assets compressed saves roughly
//! 1.1 MB in the shipped APK.

use std::ffi::CString;
use std::io;
use std::path::Path;
use std::sync::Arc;

use mp_platform::{AssetSource, normalize_asset_path};
use ndk::asset::AssetManager;

/// Thread-safe Android asset source. Paths are relative to `app/src/main/assets`.
pub struct AndroidAssetSource {
    manager: Arc<AssetManager>,
}

impl AndroidAssetSource {
    /// Wrap the activity-owned asset manager. `AAssetManager` is thread-safe and
    /// remains valid for the activity/process lifetime.
    pub fn new(manager: AssetManager) -> Self {
        Self {
            manager: Arc::new(manager),
        }
    }
}

impl AssetSource for AndroidAssetSource {
    /// The APK asset table is a virtual namespace, not a filesystem tree, so
    /// scene paths stay namespace-relative (`scenes/game.scene.json`) and may
    /// reference `../assets/...` without touching the device filesystem.
    fn root(&self) -> Option<&Path> {
        None
    }

    fn read_bytes(&self, path: &Path) -> io::Result<Vec<u8>> {
        self.read_bytes_limited(path, usize::MAX)
    }

    fn read_bytes_limited(&self, path: &Path, max_bytes: usize) -> io::Result<Vec<u8>> {
        // Normalize before opening: scenes use `../` references and Windows
        // separators must never reach the Zip asset index.
        let normalized = normalize_asset_path(Path::new(""), &path.to_string_lossy());
        let name = normalized.to_string_lossy().replace('\\', "/");
        let name = CString::new(name.trim_start_matches('/')).map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "asset path contains a NUL byte",
            )
        })?;
        let asset = self.manager.open(&name).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::NotFound,
                format!("APK asset not found: {}", path.display()),
            )
        })?;
        // `length()` is the uncompressed size for both stored and deflated
        // assets. `read_exact` goes through `AAsset_read`, which inflates on the
        // fly; `buffer()` would fail for compressed entries.
        let length = asset.length();
        crate::asset_read::read_asset_limited(asset, length, max_bytes).map_err(|error| {
            io::Error::new(
                error.kind(),
                format!("could not read APK asset {}: {error}", path.display()),
            )
        })
    }
}
