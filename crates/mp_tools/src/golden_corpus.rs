//! Single shared definition of the locked golden-image corpus.
//!
//! Used by both `mp_cli` and `docs_contract` so the corpus count, relative
//! PNG paths, and cross-OS pixel tolerance come from one constant.

/// Relative directory from the repository root holding the checked-in corpus PNGs.
/// Lives under `crates/` so `scripts/sync-public.sh` mirrors it automatically.
pub const CORPUS_DIR: &str = "crates/mp_cli/tests/goldens/corpus";

/// Exact number of checked-in golden PNGs in the locked corpus.
pub const CORPUS_COUNT: usize = 8;

/// Cross-OS pixel-difference percentage ceiling (Linux Lavapipe vs Windows WARP).
/// Applied on top of per-channel `±1` tolerance in `diff_rgba(..., 1)`.
pub const CORPUS_TOLERANCE_PCT: f64 = 1.0;

/// One checked-in entry in the locked golden-image corpus.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GoldenCorpusEntry {
    /// Logical name of the example or starter template.
    pub name: &'static str,
    /// PNG filename inside [`CORPUS_DIR`].
    pub file: &'static str,
}

/// The 8 locked starter/example golden PNGs regenerated only via `mp verify --update`.
pub const CORPUS_ENTRIES: [GoldenCorpusEntry; CORPUS_COUNT] = [
    GoldenCorpusEntry {
        name: "m0_surface",
        file: "m0_surface_t0_all.png",
    },
    GoldenCorpusEntry {
        name: "m2_arcade",
        file: "m2_arcade_t0_all.png",
    },
    GoldenCorpusEntry {
        name: "luau",
        file: "luau_t0_all.png",
    },
    GoldenCorpusEntry {
        name: "slice",
        file: "slice_t0_all.png",
    },
    GoldenCorpusEntry {
        name: "genre_arcade",
        file: "genre_arcade_t0_all.png",
    },
    GoldenCorpusEntry {
        name: "genre_puzzle",
        file: "genre_puzzle_t0_all.png",
    },
    GoldenCorpusEntry {
        name: "genre_grid",
        file: "genre_grid_t0_all.png",
    },
    GoldenCorpusEntry {
        name: "genre_card",
        file: "genre_card_t0_all.png",
    },
];
