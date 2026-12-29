//! Raw asset input shared by host tools, the runtime, and Android.
//!
//! An [`AssetSource`] reads only baked bytes (`.rgba`, `.msdf.rgba`, and JSON).
//! It performs no image decoding or font parsing. The trait contains no GPU
//! types, so deterministic headless simulation can load the same metadata as a
//! device without creating a `wgpu::Device`.

use std::io;
use std::path::{Path, PathBuf};

mod containment;
mod memory;

pub use memory::MemoryAssetSource;

/// Default upper bound for gameplay data loaded through `load_data_bytes`.
pub const MAX_DATA_ASSET_BYTES: usize = 4 * 1024 * 1024;

/// Read-only source of baked asset bytes.
///
/// Implementations must be safe to share between the game and renderer setup
/// code. Calls happen during scene/asset loading, never in the audio callback
/// or fixed-tick hot loop.
pub trait AssetSource: Send + Sync {
    /// Read an entire asset. `path` uses `/` separators on every platform.
    fn read_bytes(&self, path: &Path) -> io::Result<Vec<u8>>;

    /// Read an asset while enforcing an upper bound of `max_bytes`.
    fn read_bytes_limited(&self, path: &Path, max_bytes: usize) -> io::Result<Vec<u8>> {
        let bytes = self.read_bytes(path)?;
        if bytes.len() > max_bytes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "asset {} exceeds limit of {max_bytes} bytes",
                    path.display()
                ),
            ));
        }
        Ok(bytes)
    }

    /// Directory that `path` arguments are resolved against.
    ///
    /// `Some` for a source backed by a filesystem tree, so the runtime can
    /// anchor containment on the real root. `None` means a virtual namespace
    /// (the APK asset table, an in-memory test set): its root is the namespace
    /// root and a scene path stays relative to it, so `scenes/x.json` may use
    /// `../assets/y` without touching the host filesystem.
    fn root(&self) -> Option<&Path> {
        None
    }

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
    /// Create a source rooted at `root`.
    ///
    /// `read_bytes` only accepts paths relative to `root`: an absolute path or
    /// a `..` component is rejected, so a caller cannot use the source to read
    /// outside the directory it was given.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Root directory prepended to relative asset paths.
    pub fn root(&self) -> &Path {
        &self.root
    }
}

impl AssetSource for FsAssetSource {
    fn root(&self) -> Option<&Path> {
        Some(&self.root)
    }

    fn read_bytes(&self, path: &Path) -> io::Result<Vec<u8>> {
        let canonical_path = self.resolve_canonical(path)?;
        std::fs::read(canonical_path)
    }

    fn read_bytes_limited(&self, path: &Path, max_bytes: usize) -> io::Result<Vec<u8>> {
        use std::io::Read;
        let canonical_path = self.resolve_canonical(path)?;
        let file = std::fs::File::open(&canonical_path)?;
        let meta = file.metadata()?;
        if meta.len() > max_bytes as u64 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "asset {} ({} bytes) exceeds limit of {max_bytes} bytes",
                    path.display(),
                    meta.len()
                ),
            ));
        }
        let mut bytes = Vec::new();
        let limit = (max_bytes as u64).saturating_add(1);
        file.take(limit).read_to_end(&mut bytes)?;
        if bytes.len() > max_bytes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!(
                    "asset {} exceeds limit of {max_bytes} bytes",
                    path.display()
                ),
            ));
        }
        Ok(bytes)
    }
}

impl FsAssetSource {
    fn resolve_canonical(&self, path: &Path) -> io::Result<PathBuf> {
        // Defence in depth: `resolve_within` already rejects these, but a direct
        // `read_bytes` call must never escape the root either.
        if path.is_absolute()
            || path.has_root()
            || path
                .to_string_lossy()
                .split(['/', '\\'])
                .any(|part| part.get(..2).is_some_and(is_drive_prefix))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("asset path {} is absolute", path.display()),
            ));
        }
        if path
            .components()
            .any(|component| matches!(component, std::path::Component::ParentDir))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("asset path {} escapes its root", path.display()),
            ));
        }
        let root = if self.root.as_os_str().is_empty() {
            Path::new(".")
        } else {
            &self.root
        };
        let canonical_root = root.canonicalize().map_err(|error| {
            io::Error::new(
                error.kind(),
                format!(
                    "asset root {} could not be resolved: {error}",
                    root.display()
                ),
            )
        })?;
        let candidate = canonical_root.join(path);
        let canonical_path = candidate.canonicalize().map_err(|error| {
            io::Error::new(
                error.kind(),
                format!(
                    "asset {} (resolved path {}) could not be loaded: {error}",
                    path.display(),
                    candidate.display()
                ),
            )
        })?;
        if !canonical_path.starts_with(&canonical_root) {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "asset symlink escapes its root",
            ));
        }
        Ok(canonical_path)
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
    let base_text = normalize_extended(&slash_text(&base.to_string_lossy()));
    let reference_text = normalize_extended(&slash_text(reference));
    let reference_is_absolute = reference_text.starts_with('/')
        || reference_text
            .split('/')
            .next()
            .is_some_and(is_drive_prefix);
    let joined = if reference_is_absolute || base_text.is_empty() {
        reference_text
    } else {
        format!("{}/{}", base_text.trim_end_matches('/'), reference_text)
    };

    let mut segments = joined.split('/');
    let mut root = String::new();
    let mut skip = 0usize;
    if joined.starts_with("//") && !joined.starts_with("///") {
        root.push_str("//");
        skip = 2;
    } else if joined.starts_with('/') {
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

/// Strip Windows extended-length verbatim prefixes (`//?/` and `//?/UNC/`).
pub(super) fn normalize_extended(path: &str) -> String {
    if let Some(rest) = path.strip_prefix("//?/UNC/") {
        format!("//{rest}")
    } else if let Some(rest) = path.strip_prefix("//?/") {
        rest.to_owned()
    } else {
        path.to_owned()
    }
}

/// Whether `part` is a Windows drive prefix such as `C:`.
fn is_drive_prefix(part: &str) -> bool {
    let bytes = part.as_bytes();
    bytes.len() == 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

/// Why an asset reference cannot be used inside a project root.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AssetPathError {
    /// The reference is absolute (`/etc/passwd`, `C:\Windows`, `\\host\share`).
    Absolute,
    /// Lexical `..` traversal climbs above the project root.
    Escapes,
    /// A symlink inside the root resolves to a target outside it.
    Symlink,
}

impl std::fmt::Display for AssetPathError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Absolute => f.write_str(
                "asset reference is absolute; references are relative to the project root",
            ),
            Self::Escapes => {
                f.write_str("asset reference escapes the project root (`..` above the root)")
            }
            Self::Symlink => f.write_str(
                "asset reference resolves through a symlink that points outside the project root",
            ),
        }
    }
}

impl std::error::Error for AssetPathError {}

/// Resolve a scene-relative reference and prove it stays inside `root`.
///
/// Returns the path **relative to `root`** using `/` separators, which is what
/// [`AssetSource::read_bytes`] takes: the same resolved path then works for a
/// filesystem root and for the Android APK asset directory.
///
/// Rejected inputs, in order: absolute references, `..` traversal above the
/// root, and a symlink inside the root whose target lies outside it. `base` may
/// be absolute (the usual case, a scene path) or already root-relative; an
/// absolute `base` outside `root` is rejected.
pub fn resolve_within(
    root: &Path,
    base: &Path,
    reference: &str,
) -> Result<PathBuf, AssetPathError> {
    containment::resolve_within(root, base, reference)
}

/// Nearest ancestor of `start` that looks like a MindPalace project.
///
/// A project is a directory holding `mindpalace.toml` (declarative) or
/// `Cargo.toml` (compiled game). `start` may be the scene file or any directory
/// inside the project. Returns an absolute path when one is found, so callers
/// can anchor asset reads independently of the working directory.
pub fn find_project_root(start: &Path) -> Option<PathBuf> {
    let mut directory = if start.is_dir() {
        start.to_path_buf()
    } else {
        start.parent()?.to_path_buf()
    };
    if directory.is_relative() {
        directory = std::env::current_dir().ok()?.join(directory);
    }
    loop {
        if directory.join("mindpalace.toml").is_file() || directory.join("Cargo.toml").is_file() {
            return Some(directory);
        }
        if !directory.pop() {
            return None;
        }
    }
}

/// Root directory that anchors a scene's asset references.
///
/// The nearest marker grants an asset root only if it is a `mindpalace.toml`.
/// A Cargo-only boundary or no boundary uses the scene's own folder. Both
/// the runtime containment check and the CLI `FsAssetSource` root use this, so a
/// resolved root-relative path is always read from the directory it was checked
/// against.
///
/// The result is absolute whenever the working directory is available, so the
/// answer never depends on how the caller spelled `scene_path`.
pub fn project_root(scene_path: &Path) -> PathBuf {
    find_project_root(scene_path)
        .filter(|root| root.join("mindpalace.toml").is_file())
        .unwrap_or_else(|| absolute(scene_path.parent().unwrap_or_else(|| Path::new("."))))
}

/// Make `path` absolute against the working directory.
///
/// A `base` derived from a user-supplied scene path may be relative to the
/// working directory, while [`resolve_within`] reads a relative `base` as
/// already root-relative. Callers that derived `base` from an argument (not
/// from a previous `resolve_within` result) pass it through this first.
pub fn absolute(path: &Path) -> PathBuf {
    if path.is_absolute() {
        return path.to_path_buf();
    }
    std::env::current_dir()
        .map(|cwd| cwd.join(path))
        .unwrap_or_else(|_| path.to_path_buf())
}

/// Scene path and asset root to anchor a scene's references on.
///
/// A source that reports a [`root`](AssetSource::root) is filesystem-backed. The
/// root becomes absolute and the scene path is placed inside it: a scene path
/// that already resolves under the root is kept, and a relative one that does
/// not (it is written relative to the root, as `mp_player --path` does) is
/// joined to it. An absolute scene outside the root is left alone so
/// containment still rejects it.
///
/// A virtual source (the APK asset table, an in-memory test set) has no
/// filesystem root. Its root is the namespace root and the scene path stays
/// relative to it, which is what makes `scenes/x.json` + `../assets/y` resolve
/// inside the namespace instead of being rejected for climbing above
/// `…/scenes`.
pub fn anchor_scene(source: Option<&dyn AssetSource>, scene_path: &Path) -> (PathBuf, PathBuf) {
    match source.and_then(|source| source.root()) {
        Some(root) => {
            let root = absolute(root);
            if !scene_path.is_relative() {
                return (scene_path.to_path_buf(), root);
            }
            let under_root = root.join(scene_path);
            if under_root.exists() {
                return (under_root, root);
            }
            if let Ok(cwd) = std::env::current_dir() {
                let under_cwd = normalize_asset_path(&cwd, &scene_path.to_string_lossy());
                if under_cwd.exists()
                    && let (Ok(canon_scene), Ok(canon_root)) =
                        (under_cwd.canonicalize(), root.canonicalize())
                    && canon_scene.starts_with(&canon_root)
                {
                    return (under_cwd, root);
                }
            }
            (under_root, root)
        }
        None => {
            let text = slash_text(&scene_path.to_string_lossy());
            let parts: Vec<String> = text
                .split('/')
                .filter(|part| !part.is_empty() && *part != "." && !is_drive_prefix(part))
                .map(str::to_owned)
                .collect();
            (PathBuf::from(parts.join("/")), PathBuf::new())
        }
    }
}

/// Normalize separators to `/`.
fn slash_text(text: &str) -> String {
    text.replace('\\', "/")
}

#[cfg(test)]
mod anchor_tests {
    use super::*;

    #[test]
    fn anchor_scene_resolves_relative_path_against_source_root_not_foreign_cwd() {
        let dir = std::env::temp_dir().join(format!("mp-anchor-root-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("scenes")).unwrap();
        std::fs::create_dir_all(dir.join("assets")).unwrap();
        std::fs::write(dir.join("scenes/main.scene.json"), "{}").unwrap();
        std::fs::write(dir.join("assets/data.txt"), "ok").unwrap();

        let source = FsAssetSource::new(&dir);
        let (scene, root) = anchor_scene(Some(&source), Path::new("scenes/main.scene.json"));
        assert_eq!(root, absolute(&dir));
        assert_eq!(scene, absolute(&dir).join("scenes/main.scene.json"));
        let resolved = resolve_within(&root, scene.parent().unwrap(), "../assets/data.txt")
            .expect("relative asset should resolve under source root");
        assert_eq!(source.read_string(&resolved).unwrap(), "ok");

        let err = source
            .read_bytes(Path::new("assets/missing.bin"))
            .unwrap_err();
        let msg = err.to_string();
        assert!(
            msg.contains("assets/missing.bin") || msg.contains("missing.bin"),
            "expected resolved path in error: {msg}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
