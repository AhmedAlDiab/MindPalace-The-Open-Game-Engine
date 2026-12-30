//! Comment-aware URL scanning helpers for `mp build web --playable` / `--validate-only`.
//!
//! Strips JS/CSS single-line (`// ...`) and block (`/* ... */`) comments outside
//! string literals and skips `LICENSE*`, `OFL*`, and `NOTICE*` text assets so
//! benign attribution links (e.g. `wasm-bindgen` header comments or font OFL
//! files) never trigger false positives, while executable `http://`/`https://`
//! URLs and HTML attributes continue to fail closed.

/// Return `true` when the asset basename is a license/attribution notice.
pub(crate) fn is_license_asset(rel_path: &str) -> bool {
    let base = rel_path.rsplit(['/', '\\']).next().unwrap_or(rel_path);
    let upper = base.to_ascii_uppercase();
    upper.starts_with("LICENSE") || upper.starts_with("OFL") || upper.starts_with("NOTICE")
}

/// Strip JS/CSS `// ...` and `/* ... */` comments outside single-quoted,
/// double-quoted, and template string literals (respecting backslash escapes).
pub(crate) fn strip_js_css_comments(src: &str) -> String {
    let bytes = src.as_bytes();
    let mut out = String::with_capacity(src.len());
    let mut i = 0usize;
    let mut quote: Option<u8> = None;

    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = quote {
            out.push(b as char);
            if b == b'\\' && i + 1 < bytes.len() {
                out.push(bytes[i + 1] as char);
                i += 2;
                continue;
            }
            if b == q {
                quote = None;
            }
            i += 1;
            continue;
        }
        if matches!(b, b'\'' | b'"' | b'`') {
            quote = Some(b);
            out.push(b as char);
            i += 1;
            continue;
        }
        if b == b'/' && i + 1 < bytes.len() {
            let next = bytes[i + 1];
            if next == b'/' {
                i += 2;
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            if next == b'*' {
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    if bytes[i] == b'\n' {
                        out.push('\n');
                    }
                    i += 1;
                }
                i = (i + 2).min(bytes.len());
                continue;
            }
        }
        if let Some(ch) = src[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    out
}

/// Strip HTML comments, JS/CSS comments inside `<script>`/`<style>` blocks, and
/// JS comments inside single-file `const MP_GLUE_JS = "...";` string literals.
/// Also drops `const MP_BUNDLED_FILES = {...};` payload bodies (scanned
/// separately when packaging).
pub(crate) fn strip_html_comments_and_script_comments(html: &str) -> String {
    let mut no_html_comments = String::with_capacity(html.len());
    let mut rest = html;
    while let Some(idx) = rest.find("<!--") {
        no_html_comments.push_str(&rest[..idx]);
        let after = &rest[idx + 4..];
        if let Some(end) = after.find("-->") {
            rest = &after[end + 3..];
        } else {
            rest = "";
            break;
        }
    }
    no_html_comments.push_str(rest);

    let mut out = String::with_capacity(no_html_comments.len());
    let mut cursor = no_html_comments.as_str();
    while let Some(lt) = cursor.find('<') {
        out.push_str(&cursor[..lt]);
        let tag_start = &cursor[lt..];
        let lower_prefix = tag_start
            .get(..8)
            .map(|s| s.to_ascii_lowercase())
            .unwrap_or_default();
        let (is_script, is_style) = (
            lower_prefix.starts_with("<script"),
            lower_prefix.starts_with("<style"),
        );
        if !is_script && !is_style {
            out.push('<');
            cursor = &tag_start[1..];
            continue;
        }
        let Some(gt) = tag_start.find('>') else {
            out.push_str(tag_start);
            cursor = "";
            break;
        };
        let open_tag = &tag_start[..=gt];
        out.push_str(open_tag);
        let close_needle = if is_script { "</script>" } else { "</style>" };
        let body_and_rest = &tag_start[gt + 1..];
        let lower_body = body_and_rest.to_ascii_lowercase();
        let Some(close_idx) = lower_body.find(close_needle) else {
            out.push_str(&strip_js_css_comments(body_and_rest));
            cursor = "";
            break;
        };
        let body = &body_and_rest[..close_idx];
        if is_script {
            out.push_str(&sanitize_script_body(body));
        } else {
            out.push_str(&strip_js_css_comments(body));
        }
        let close_end = close_idx + close_needle.len();
        out.push_str(&body_and_rest[close_idx..close_end]);
        cursor = &body_and_rest[close_end..];
    }
    out.push_str(cursor);
    out
}

fn sanitize_script_body(body: &str) -> String {
    let mut cleaned = strip_js_css_comments(body);
    // Single-file bundles embed JS glue as a JSON string literal: unescape it
    // and strip its JS comments before URL scanning so `wasm-bindgen` header
    // comments do not trigger false positives.
    if let Some(pos) = cleaned.find("const MP_GLUE_JS = ") {
        let val_start = pos + "const MP_GLUE_JS = ".len();
        let rest = &cleaned[val_start..];
        if let Some(semi) = rest.find(";\n").or_else(|| rest.find(';')) {
            let literal = rest[..semi].trim();
            if let Ok(unescaped) = serde_json::from_str::<String>(literal) {
                let stripped_glue = strip_js_css_comments(&unescaped);
                let mut rebuilt = String::with_capacity(cleaned.len());
                rebuilt.push_str(&cleaned[..val_start]);
                rebuilt.push_str(&stripped_glue);
                rebuilt.push_str(&rest[semi..]);
                cleaned = rebuilt;
            }
        }
    }
    cleaned
}

/// Return `true` if `content` contains any `http://` or `https://` URL after
/// stripping JS/CSS/HTML comments.
pub(crate) fn contains_external_url_in_js(js: &str) -> bool {
    let stripped = strip_js_css_comments(js).to_ascii_lowercase();
    stripped.contains("http://") || stripped.contains("https://")
}

/// Return a ~60-byte UTF-8-safe snippet around the first `http://` or `https://` occurrence.
pub(crate) fn first_external_url_snippet(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let pos = match (lower.find("http://"), lower.find("https://")) {
        (Some(a), Some(b)) => a.min(b),
        (Some(a), None) => a,
        (None, Some(b)) => b,
        (None, None) => return None,
    };
    let mut start = pos.saturating_sub(20);
    while start > 0 && !text.is_char_boundary(start) {
        start -= 1;
    }
    let mut end = (pos + 40).min(text.len());
    while end < text.len() && !text.is_char_boundary(end) {
        end += 1;
    }
    let snippet = text[start..end]
        .chars()
        .map(|ch| if ch == '\n' || ch == '\r' { ' ' } else { ch })
        .collect::<String>();
    Some(snippet.trim().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_js_comments_without_stripping_string_urls() {
        let benign = "// https://rustwasm.github.io/wasm-bindgen/\n/* https://example.com */\nexport const ok = 1;\n";
        assert!(!contains_external_url_in_js(benign));

        let evil = "fetch(\"https://evil.example/data\");\n";
        assert!(contains_external_url_in_js(evil));

        let evil_after_comment = "// benign\nconst u = 'http://evil.example';\n";
        assert!(contains_external_url_in_js(evil_after_comment));
    }

    #[test]
    fn skips_license_assets() {
        assert!(is_license_asset("fonts/OFL.txt"));
        assert!(is_license_asset("LICENSE"));
        assert!(is_license_asset("assets/notice-third-party.md"));
        assert!(!is_license_asset("assets/data.json"));
        assert!(!is_license_asset("scripts/main.js"));
    }

    #[test]
    fn html_sanitizer_allows_comment_urls_and_catches_script_src() {
        let glue = "// https://rustwasm.github.io/docs\nexport function init() {}";
        let glue_json = serde_json::to_string(glue).unwrap();
        let html = format!(
            "<html><head><script>\nconst MP_GLUE_JS = {glue_json};\n</script></head></html>"
        );
        let sanitized = strip_html_comments_and_script_comments(&html);
        assert!(!sanitized.contains("https://"));

        let bad = "<html><head><script src=\"https://evil.example/x.js\"></script></head></html>";
        let bad_sanitized = strip_html_comments_and_script_comments(bad);
        assert!(bad_sanitized.contains("https://evil.example/x.js"));
    }

    #[test]
    fn first_external_url_snippet_captures_surrounding_context() {
        let js = "const endpoint = \"https://evil.example/api/v1/track?id=1\";\n";
        let snippet = first_external_url_snippet(js).expect("must find url");
        assert!(snippet.contains("https://evil.example"), "{snippet}");
        assert!(snippet.len() <= 64, "snippet too long: {snippet}");
        assert!(first_external_url_snippet("const ok = 42;").is_none());
    }
}
