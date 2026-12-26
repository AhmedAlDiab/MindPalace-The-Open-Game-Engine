//! Contract tests for the locked golden-image corpus.
//!
//! Reads the single shared constants (`CORPUS_DIR`, `CORPUS_COUNT`,
//! `CORPUS_ENTRIES`, `CORPUS_TOLERANCE_PCT`) from `mp_tools::golden_corpus`.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use mp_tools::golden_corpus::{CORPUS_COUNT, CORPUS_DIR, CORPUS_ENTRIES, CORPUS_TOLERANCE_PCT};
use mp_tools::png_ops::read_png;

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

#[test]
fn golden_corpus_matches_shared_constant_and_contains_valid_pngs() {
    assert_eq!(CORPUS_ENTRIES.len(), CORPUS_COUNT);
    const { assert!(CORPUS_TOLERANCE_PCT > 0.0 && CORPUS_TOLERANCE_PCT <= 1.0) };

    let corpus_dir = repo_root().join(CORPUS_DIR);
    assert!(
        corpus_dir.is_dir(),
        "missing golden corpus directory: {}",
        corpus_dir.display()
    );

    let mut expected: BTreeSet<&str> = BTreeSet::new();
    for entry in CORPUS_ENTRIES {
        assert!(
            expected.insert(entry.file),
            "duplicate corpus entry: {}",
            entry.file
        );
        let path = corpus_dir.join(entry.file);
        assert!(
            path.is_file(),
            "missing golden corpus PNG `{}` ({})",
            entry.name,
            path.display()
        );
        let img = read_png(&path).unwrap_or_else(|e| panic!("invalid PNG {}: {e}", path.display()));
        assert!(
            img.width > 0 && img.height > 0,
            "zero-size PNG: {}",
            path.display()
        );
        // Ensure image is non-blank (at least 2 distinct pixel colors).
        let first = &img.rgba[..4];
        let non_uniform = img.rgba.as_chunks::<4>().0.iter().any(|px| px != first);
        assert!(
            non_uniform,
            "golden corpus PNG appears completely blank/uniform: {}",
            path.display()
        );
    }

    let mut actual: BTreeSet<String> = BTreeSet::new();
    for entry in std::fs::read_dir(&corpus_dir).expect("read corpus dir") {
        let path = entry.expect("dir entry").path();
        if path.extension().and_then(|e| e.to_str()) == Some("png") {
            actual.insert(
                path.file_name()
                    .and_then(|n| n.to_str())
                    .expect("utf8 png name")
                    .to_owned(),
            );
        }
    }
    let expected_owned: BTreeSet<String> = expected.into_iter().map(str::to_owned).collect();
    assert_eq!(
        actual, expected_owned,
        "corpus PNG set must match CORPUS_ENTRIES exactly"
    );
}
