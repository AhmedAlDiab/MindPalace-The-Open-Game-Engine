//! Pure-Rust iterative Levenshtein did-you-mean matcher (`0` external crates).

/// Return up to `max_results` closest matches from `candidates`, sorted
/// deterministically by `(edit_distance, prefix_penalty, candidate)`.
pub(crate) fn nearest_matches<'a>(
    needle: &str,
    candidates: &[&'a str],
    max_results: usize,
) -> Vec<&'a str> {
    if needle.is_empty() || max_results == 0 || candidates.is_empty() {
        return Vec::new();
    }
    let lower = needle.to_ascii_lowercase();
    let max_dist = (lower.chars().count() / 2).max(2);
    let mut scored: Vec<(usize, u8, &'a str)> = candidates
        .iter()
        .copied()
        .filter_map(|cand| {
            let cand_lower = cand.to_ascii_lowercase();
            let dist = levenshtein(&lower, &cand_lower);
            let is_prefix = cand_lower.starts_with(&lower) || lower.starts_with(&cand_lower);
            if dist <= max_dist || is_prefix {
                Some((dist, if is_prefix { 0 } else { 1 }, cand))
            } else {
                None
            }
        })
        .collect();
    scored.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(b.2)));
    scored
        .into_iter()
        .take(max_results)
        .map(|(_, _, c)| c)
        .collect()
}

/// Format an optional `"did you mean ...? "` prefix for hint strings.
pub(crate) fn format_suggestion_prefix(needle: &str, candidates: &[&str]) -> String {
    let matches = nearest_matches(needle, candidates, 2);
    match matches.as_slice() {
        [] => String::new(),
        [only] => format!("did you mean `{only}`? "),
        [a, b] => format!("did you mean `{a}` or `{b}`? "),
        _ => unreachable!(),
    }
}

fn levenshtein(a: &str, b: &str) -> usize {
    let b_chars: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b_chars.len()).collect();
    let mut curr = vec![0usize; b_chars.len() + 1];
    for (i, ac) in a.chars().enumerate() {
        curr[0] = i + 1;
        for (j, &bc) in b_chars.iter().enumerate() {
            let cost = usize::from(ac != bc);
            curr[j + 1] = (prev[j + 1] + 1).min(curr[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut curr);
    }
    prev[b_chars.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nearest_matches_handles_typos_and_case() {
        let valid = ["Transform", "ShapeSdf", "SpriteRenderer", "Camera2D"];
        assert_eq!(nearest_matches("Transfom", &valid, 2), vec!["Transform"]);
        assert_eq!(nearest_matches("shapesdf", &valid, 1), vec!["ShapeSdf"]);
        assert!(nearest_matches("zzzzzzzzzz", &valid, 2).is_empty());
    }
}
