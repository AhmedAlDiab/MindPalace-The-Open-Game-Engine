//! Bounded, filesystem-independent storage for baked assets.

use std::collections::HashMap;
use std::io;
use std::path::Path;

use super::AssetSource;

/// An in-memory asset source keyed by root-relative, slash-separated paths.
pub struct MemoryAssetSource {
    entries: HashMap<String, Box<[u8]>>,
    total_bytes: usize,
    max_total_bytes: usize,
    max_entries: usize,
}

impl MemoryAssetSource {
    /// Create an empty source limited by the combined UTF-8 path and payload byte lengths
    /// of all stored assets, and by the number of entries.
    pub fn new(max_total_bytes: usize, max_entries: usize) -> Self {
        Self {
            entries: HashMap::new(),
            total_bytes: 0,
            max_total_bytes,
            max_entries,
        }
    }

    /// Add one asset, charging its UTF-8 path bytes and payload bytes to the total.
    /// Invalid paths, duplicates, and limit violations leave the source unchanged.
    pub fn insert(&mut self, path: &str, bytes: Vec<u8>) -> io::Result<()> {
        let key = validate_key(Some(path))?;
        if self.entries.contains_key(key) {
            return Err(io::Error::new(
                io::ErrorKind::AlreadyExists,
                "asset path already exists",
            ));
        }
        if self.entries.len() >= self.max_entries {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "asset entry limit exceeded",
            ));
        }
        let total_bytes = self
            .total_bytes
            .checked_add(key.len())
            .and_then(|total| total.checked_add(bytes.len()))
            .filter(|&total| total <= self.max_total_bytes)
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::InvalidData, "asset byte limit exceeded")
            })?;
        self.entries
            .insert(key.to_owned(), bytes.into_boxed_slice());
        self.total_bytes = total_bytes;
        Ok(())
    }
}

impl AssetSource for MemoryAssetSource {
    fn read_bytes(&self, path: &Path) -> io::Result<Vec<u8>> {
        self.read_bytes_limited(path, usize::MAX)
    }

    fn read_bytes_limited(&self, path: &Path, max_bytes: usize) -> io::Result<Vec<u8>> {
        let key = validate_key(path.to_str())?;
        let bytes = self
            .entries
            .get(key)
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "asset not found"))?;
        if bytes.len() > max_bytes {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("asset {key} exceeds limit of {max_bytes} bytes"),
            ));
        }
        Ok(bytes.to_vec())
    }
}

fn validate_key(path: Option<&str>) -> io::Result<&str> {
    path.filter(|key| {
        !key.contains(['\0', '\\', ':'])
            && !key.split('/').any(|part| matches!(part, "" | "." | ".."))
    })
    .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "invalid virtual asset path"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assets::{AssetPathError, anchor_scene, resolve_within};

    #[test]
    fn resolves_contained_scene_relative_assets() {
        let mut source = MemoryAssetSource::new("assets/tile.rgba".len() + 4, 1);
        source.insert("assets/tile.rgba", vec![1, 2, 3, 4]).unwrap();
        assert!(source.root().is_none());
        let (scene, root) = anchor_scene(Some(&source), Path::new("scenes/level.json"));
        let base = scene.parent().unwrap();
        let path = resolve_within(&root, base, "../assets/tile.rgba").unwrap();
        assert_eq!(source.read_bytes(&path).unwrap(), [1, 2, 3, 4]);
        assert_eq!(
            resolve_within(&root, base, "../../assets/tile.rgba"),
            Err(AssetPathError::Escapes)
        );
    }

    #[test]
    fn limited_reads_and_inserts_respect_budgets() {
        let mut source = MemoryAssetSource::new(6, 2);
        let path = Path::new("a");
        source.insert("a", vec![1, 2]).unwrap();
        assert_eq!(
            source.read_bytes_limited(path, 1).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(source.read_bytes_limited(path, 2).unwrap(), [1, 2]);
        assert_eq!(
            source.insert("b", vec![3, 4, 5]).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(
            source.read_bytes(Path::new("b")).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        source.insert("b", vec![3]).unwrap();
        assert_eq!(
            source.insert("c", Vec::new()).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
    }

    #[test]
    fn over_budget_utf8_key_with_empty_payload_preserves_slot_and_budget() {
        let mut source = MemoryAssetSource::new(1, 1);
        assert_eq!(
            source.insert("é", Vec::new()).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(
            source.read_bytes(Path::new("é")).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        source.insert("a", Vec::new()).unwrap();
        assert!(source.read_bytes(Path::new("a")).unwrap().is_empty());
    }

    #[test]
    fn rejects_duplicate_and_invalid_keys_without_mutation() {
        let mut source = MemoryAssetSource::new(6, 2);
        source.insert("a/b", vec![1]).unwrap();
        assert_eq!(
            source.insert("a/b", vec![2]).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        for key in [
            "", "/a", "a//b", "a/", ".", "a/./b", "a/../b", "a\\b", "C:b", "a\0b",
        ] {
            assert_eq!(
                source.insert(key, vec![2]).unwrap_err().kind(),
                io::ErrorKind::InvalidInput,
                "{key:?}"
            );
        }
        source.insert("c", vec![2]).unwrap();
        assert_eq!(source.read_bytes(Path::new("a/b")).unwrap(), [1]);
    }
}
