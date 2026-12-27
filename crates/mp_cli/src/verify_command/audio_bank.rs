//! Deterministic project audio clip loader for `mp verify` offline hashing.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use mp_runtime::audio::ClipBank;

/// Scans `<root>/assets/audio` and `<root>/audio` in sorted order and decodes
/// supported `.wav` / `.ogg` files into a shared [`ClipBank`].
pub(crate) fn load_project_clip_bank(root: &Path) -> Arc<ClipBank> {
    let mut bank = ClipBank::new();
    let mut files: Vec<PathBuf> = Vec::new();
    for rel in ["assets/audio", "audio"] {
        let dir = root.join(rel);
        collect_audio_files(&dir, &mut files);
    }
    files.sort();
    files.dedup();
    for path in files {
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .map(str::to_ascii_lowercase);
        let decoded = match ext.as_deref() {
            Some("wav") => mp_runtime::audio::decode_wav(&bytes)
                .ok()
                .map(|clip| clip.samples().to_vec().into_boxed_slice()),
            Some("ogg") => mp_runtime::audio::decode_ogg(&bytes)
                .ok()
                .map(Vec::into_boxed_slice),
            _ => None,
        };
        if let Some(samples) = decoded {
            let _ = bank.add_samples(samples);
        }
    }
    bank.into_shared()
}

fn collect_audio_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_audio_files(&path, out);
        } else if let Some(ext) = path.extension().and_then(|e| e.to_str())
            && matches!(ext.to_ascii_lowercase().as_str(), "wav" | "ogg")
        {
            out.push(path);
        }
    }
}
