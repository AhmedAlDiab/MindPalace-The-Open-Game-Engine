//! Deterministic asset pruning rules for generated `mp_web.json` manifests.

use std::collections::BTreeMap;

use crate::manifest::WebSection;
use crate::rust_tools::wildcard_match;

/// Prune host-only preview assets and configured `[web] exclude_assets` patterns.
///
/// Always retains the main `scene` file and `LICENSE*`/`NOTICE*` files unless
/// explicitly matched by `exclude_assets`. Source `.ttf`/`.otf` files are pruned
/// by default only when a baked `.msdf.json` exists in the project.
pub(crate) fn prune_assets(
    files: &mut BTreeMap<String, u64>,
    scene: &str,
    web: &WebSection,
) -> usize {
    let has_baked_msdf = files
        .keys()
        .any(|path| path.to_ascii_lowercase().ends_with(".msdf.json"));
    let mut excluded = 0usize;
    files.retain(|path, _| {
        if path == scene {
            return true;
        }
        if web
            .exclude_assets
            .iter()
            .any(|pattern| matches_pattern(path, pattern))
        {
            excluded += 1;
            return false;
        }
        if web
            .include_assets
            .iter()
            .any(|pattern| matches_pattern(path, pattern))
        {
            return true;
        }
        if is_license_or_notice(path) {
            return true;
        }
        let lower = path.to_ascii_lowercase();
        if lower.ends_with(".msdf.png") {
            excluded += 1;
            return false;
        }
        if has_baked_msdf && (lower.ends_with(".ttf") || lower.ends_with(".otf")) {
            excluded += 1;
            return false;
        }
        true
    });
    excluded
}

fn is_license_or_notice(bundle_path: &str) -> bool {
    let base = bundle_path.rsplit('/').next().unwrap_or(bundle_path);
    let upper = base.to_ascii_uppercase();
    upper.starts_with("LICENSE") || upper.starts_with("NOTICE")
}

fn matches_pattern(bundle_path: &str, raw_pattern: &str) -> bool {
    let pat = raw_pattern
        .replace('\\', "/")
        .trim()
        .trim_start_matches("./")
        .trim_start_matches('/')
        .to_owned();
    if pat.is_empty() {
        return false;
    }
    let path_lower = bundle_path.to_ascii_lowercase();
    let pat_lower = pat.to_ascii_lowercase();
    if pat_lower.contains('*') || pat_lower.contains('?') {
        if wildcard_match(&pat_lower, &path_lower) {
            return true;
        }
        if !pat_lower.contains('/') {
            let base = path_lower.rsplit('/').next().unwrap_or(&path_lower);
            return wildcard_match(&pat_lower, base);
        }
        return false;
    }
    let trimmed_dir = pat_lower.trim_end_matches('/');
    path_lower == pat_lower
        || path_lower.ends_with(&pat_lower)
        || (!trimmed_dir.is_empty()
            && path_lower.starts_with(trimmed_dir)
            && path_lower.as_bytes().get(trimmed_dir.len()) == Some(&b'/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prunes_host_only_msdf_png_and_ttf_when_baked_msdf_exists_but_keeps_licenses() {
        let mut files = BTreeMap::from([
            ("assets/font.ttf".to_owned(), 100),
            ("assets/font.msdf.png".to_owned(), 200),
            ("assets/font.msdf.json".to_owned(), 300),
            ("assets/font.msdf.rgba".to_owned(), 400),
            ("assets/LICENSE.txt".to_owned(), 50),
            ("assets/NOTICE".to_owned(), 25),
            ("assets/raw/debug.raw".to_owned(), 60),
            ("scenes/main.scene.json".to_owned(), 80),
        ]);
        let web = WebSection {
            exclude_assets: vec!["*.raw".to_owned()],
            include_assets: vec![],
            compress_assets: false,
            ..Default::default()
        };
        let excluded = prune_assets(&mut files, "scenes/main.scene.json", &web);
        assert_eq!(excluded, 3);
        assert!(!files.contains_key("assets/font.ttf"));
        assert!(!files.contains_key("assets/font.msdf.png"));
        assert!(!files.contains_key("assets/raw/debug.raw"));
        assert!(files.contains_key("assets/font.msdf.json"));
        assert!(files.contains_key("assets/font.msdf.rgba"));
        assert!(files.contains_key("assets/LICENSE.txt"));
        assert!(files.contains_key("assets/NOTICE"));
        assert!(files.contains_key("scenes/main.scene.json"));
    }

    #[test]
    fn keeps_ttf_when_no_baked_msdf_exists_or_when_included() {
        let mut without_baked = BTreeMap::from([
            ("assets/font.ttf".to_owned(), 100),
            ("scenes/main.scene.json".to_owned(), 80),
        ]);
        assert_eq!(
            prune_assets(
                &mut without_baked,
                "scenes/main.scene.json",
                &WebSection::default()
            ),
            0
        );
        assert!(without_baked.contains_key("assets/font.ttf"));

        let mut with_include = BTreeMap::from([
            ("assets/font.ttf".to_owned(), 100),
            ("assets/font.msdf.json".to_owned(), 100),
            ("scenes/main.scene.json".to_owned(), 80),
        ]);
        let web = WebSection {
            exclude_assets: vec![],
            include_assets: vec!["assets/font.ttf".to_owned()],
            compress_assets: false,
            ..Default::default()
        };
        assert_eq!(
            prune_assets(&mut with_include, "scenes/main.scene.json", &web),
            0
        );
        assert!(with_include.contains_key("assets/font.ttf"));
    }
}
