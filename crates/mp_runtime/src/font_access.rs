//! Font lookup helpers for styled UI emission (inherent `GameApp` impl kept
//! out of the already-oversized crate root).

use crate::{FontAsset, GameApp};

impl GameApp {
    /// MSDF font asset by its scene reference (e.g. `fonts/ui.msdf.json`).
    pub fn font_asset(&self, reference: &str) -> Option<&FontAsset> {
        self.fonts.get(reference)
    }

    /// The scene's first font asset (sorted by reference) — the default UI
    /// font when a document does not name one.
    pub fn first_font(&self) -> Option<&FontAsset> {
        self.fonts
            .iter()
            .find(|(key, _)| !key.starts_with("@background/"))
            .map(|(_, font)| font)
    }
}
