//! Cold script requests only. Native callers retain their existing path policy.

use std::path::{Path, PathBuf};

use crate::GameApp;

impl GameApp {
    fn script_scene_path(&self, path: &str) -> Option<PathBuf> {
        let source = self.asset_source.as_ref()?;
        // Inspect the original spelling before Path can erase empty or dot components.
        if path.len() > 1024
            || path.contains([':', '\\', '\0'])
            || path.split('/').any(|part| matches!(part, "" | "." | ".."))
            || Path::new(path).extension()? != "json"
        {
            return None;
        }
        // Virtual sources have an empty root. The native loader repeats containment
        // at commit time, when filesystem links may have changed.
        let resolved =
            mp_platform::assets::resolve_within(&self.asset_root, &self.asset_root, path).ok()?;
        // Root-backed sources can reject a missing target at request time.
        // Virtual/memory sources keep every read deferred until commit.
        if source.root().is_some() && source.read_bytes(&resolved).is_err() {
            return None;
        }
        Some(resolved)
    }

    /// Accept a root-relative replacement, restarting the outgoing transition.
    /// A true result is not a commit; deferred failures go to `take_scene_error`.
    pub fn script_scene_load(&mut self, path: &str) -> bool {
        let Some(path) = self.script_scene_path(path) else {
            return false;
        };
        self.request_scene_swap(path);
        true
    }

    /// Queue an overlay only if the path, pending work and stack depth allow it.
    pub fn script_scene_push(&mut self, path: &str) -> bool {
        self.script_scene_path(path)
            .is_some_and(|path| self.push_scene(path))
    }
}
