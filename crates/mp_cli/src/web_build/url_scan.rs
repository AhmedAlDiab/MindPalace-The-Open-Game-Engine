//! Comment-aware URL scanning helpers for `mp build web --playable` / `--validate-only`.
//!
//! Inspect JavaScript regexes conservatively, preserve CSS slash values, and
//! ignore attribution comments and license assets without rewriting bundled bytes.

#[derive(Clone, Copy, PartialEq, Eq)]
enum Language {
    Rust,
    JavaScript,
    Css,
}

/// Return `true` when the asset basename is a license/attribution notice.
pub(crate) fn is_license_asset(rel_path: &str) -> bool {
    let base = rel_path.rsplit(['/', '\\']).next().unwrap_or(rel_path);
    let upper = base.to_ascii_uppercase();
    upper.starts_with("LICENSE") || upper.starts_with("OFL") || upper.starts_with("NOTICE")
}

/// Retain Rust's LF-only comment semantics for bindgen source inspection.
pub(crate) fn strip_js_css_comments(src: &str) -> String {
    strip_comments(src, Language::Rust)
}

fn strip_comments(src: &str, language: Language) -> String {
    if language == Language::JavaScript {
        return super::inline_modules::strip_lexed_comments(src);
    }
    let mut out = String::with_capacity(src.len());
    let mut chars = src.chars().peekable();
    let mut quote = None;
    let line_end =
        |c| c == '\n' || (language != Language::Rust && "\r\u{2028}\u{2029}".contains(c));
    while let Some(c) = chars.next() {
        if let Some(q) = quote {
            out.push(c);
            if c == '\\' {
                out.extend(chars.next());
            } else if c == q {
                quote = None;
            }
            continue;
        }
        if matches!(c, '\'' | '"' | '`') {
            quote = Some(c);
            out.push(c);
            continue;
        }
        if c == '/' {
            if chars.peek() == Some(&'/') {
                if language == Language::Css
                    && ["http:", "https:"].iter().any(|scheme| {
                        out.get(out.len().saturating_sub(scheme.len())..)
                            .is_some_and(|tail| tail.eq_ignore_ascii_case(scheme))
                    })
                {
                    out.push_str("//");
                    chars.next();
                    continue;
                }
                chars.next();
                while chars.peek().is_some_and(|c| !line_end(*c)) {
                    chars.next();
                }
                continue;
            }
            if chars.peek() == Some(&'*') {
                chars.next();
                while let Some(c) = chars.next() {
                    if c == '*' && chars.peek() == Some(&'/') {
                        chars.next();
                        break;
                    }
                    if line_end(c) {
                        out.push(c);
                    }
                }
                continue;
            }
        }
        out.push(c);
    }
    out
}

/// Strip HTML comments, JS/CSS comments inside `<script>`/`<style>` blocks, and
/// JS comments inside single-file `const MP_GLUE_JS = "...";` string literals.
pub(crate) fn strip_html_comments_and_script_comments(html: &str) -> String {
    let mut no_html_comments = String::with_capacity(html.len());
    let mut rest = html;
    while let Some((before, after)) = rest.split_once("<!--") {
        no_html_comments.push_str(before);
        rest = after.split_once("-->").map_or("", |(_, tail)| tail);
    }
    no_html_comments.push_str(rest);

    let mut out = String::with_capacity(no_html_comments.len());
    let mut cursor = no_html_comments.as_str();
    while let Some(lt) = cursor.find('<') {
        out.push_str(&cursor[..lt]);
        let tag_start = &cursor[lt..];
        let lower_prefix = tag_start.get(..8).unwrap_or("").to_ascii_lowercase();
        let is_script = lower_prefix.starts_with("<script");
        if !is_script && !lower_prefix.starts_with("<style") {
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
        let close_idx = lower_body.find(close_needle).unwrap_or(body_and_rest.len());
        let body = &body_and_rest[..close_idx];
        let cleaned = if is_script {
            sanitize_script_body(body)
        } else {
            strip_comments(body, Language::Css)
        };
        out.push_str(&cleaned);
        let close_end = (close_idx + close_needle.len()).min(body_and_rest.len());
        out.push_str(&body_and_rest[close_idx..close_end]);
        cursor = &body_and_rest[close_end..];
    }
    out.push_str(cursor);
    out
}

fn sanitize_script_body(body: &str) -> String {
    let mut cleaned = strip_comments(body, Language::JavaScript);
    // Single-file bundles embed JS glue as a JSON string literal: unescape it
    // and strip its JS comments before URL scanning so `wasm-bindgen` header
    // comments do not trigger false positives.
    if let Some(pos) = cleaned.find("const MP_GLUE_JS = ") {
        let val_start = pos + "const MP_GLUE_JS = ".len();
        let rest = &cleaned[val_start..];
        if let Some(semi) = rest.find(";\n").or_else(|| rest.find(';')) {
            let literal = rest[..semi].trim();
            if let Ok(unescaped) = serde_json::from_str::<String>(literal) {
                let stripped_glue = strip_comments(&unescaped, Language::JavaScript);
                cleaned.replace_range(val_start..val_start + semi, &stripped_glue);
            }
        }
    }
    cleaned
}

/// Return whether JavaScript contains an external URL outside comments.
pub(crate) fn contains_external_url_in_js(js: &str) -> bool {
    let stripped = strip_comments(js, Language::JavaScript).to_ascii_lowercase();
    stripped.contains("http://") || stripped.contains("https://")
}

/// Inspect CSS without applying JavaScript's slash or numeric grammar.
pub(super) fn contains_external_url_in_css(css: &str) -> bool {
    let stripped = strip_comments(css, Language::Css).to_ascii_lowercase();
    stripped.contains("http://") || stripped.contains("https://")
}

/// Return a ~60-byte UTF-8-safe snippet around the first `http://` or `https://` occurrence.
pub(crate) fn first_external_url_snippet(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let pos = [lower.find("http://"), lower.find("https://")]
        .into_iter()
        .flatten()
        .min()?;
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
        for benign in [
            r#"const r = /'/g; // https://example.org/license"#,
            r#"const r = /"/; // https://example.org/license"#,
            r#"const r = /[///*"'\\]\/\\/gi; // https://example.org/license"#,
            "const s = `outer ${`inner`}`; // https://example.org/license",
        ] {
            assert!(!contains_external_url_in_js(benign));
        }
        for evil in [
            "fetch(\"https://evil.example/data\");\n",
            "// benign\nconst u = 'http://evil.example';\n",
            "const n = 16 / 4; fetch('https://forbidden.invalid');",
            "const r = /[https://]/;",
            "const s = `outer ${`https://example.invalid`}`;",
            "/* https://original.invalid */ const r = /unterminated ' https://forbidden.invalid",
            "if (true) /ambiguous/; // https://original.invalid",
            "let b=2,g=1;if(false){}else /a//b/g;fetch('https://evil.example/x');",
            "let b=2,g=1;do /a//b/g;while(false);fetch('https://evil.example/x');",
            "let b=2,g=1;export default /a//b/g;fetch('https://evil.example/x');",
        ] {
            assert!(contains_external_url_in_js(evil));
        }
    }

    #[test]
    fn js_line_comments_end_at_ecmascript_terminators() {
        for end in ["\n", "\r", "\r\n", "\u{2028}", "\u{2029}"] {
            for escape in ["", "\\"] {
                let malformed = format!("// https://original.invalid\nconst r = /a{escape}{end}/;");
                assert!(contains_external_url_in_js(&malformed));
            }
            let source = format!("// attribution é https://ignored.invalid{end}const x = 'é\\\"';");
            assert!(!contains_external_url_in_js(&source));
            assert_eq!(
                strip_comments(&source, Language::JavaScript),
                format!("{end}const x = 'é\\\"';")
            );
            let source =
                format!("// attribution é{end}const s = `outer ${{`https://forbidden.invalid`}}`;");
            assert!(contains_external_url_in_js(&source));
            let json = serde_json::to_string(&source).unwrap();
            for body in [source, format!("const MP_GLUE_JS = {json};\n")] {
                let html = format!("<!-- https://ignored.invalid --><script>{body}</script>");
                assert!(
                    strip_html_comments_and_script_comments(&html)
                        .contains("https://forbidden.invalid")
                );
            }
        }
    }

    #[test]
    fn rust_line_comment_scanning_retains_existing_behavior() {
        for end in ["\r", "\u{2028}", "\u{2029}"] {
            let source = format!("// comment{end}#[wasm_bindgen(start)]\nfn main() {{}}");
            assert_eq!(strip_js_css_comments(&source), "\nfn main() {}");
        }
        assert_eq!(
            strip_js_css_comments("// comment\r\n#[wasm_bindgen(start)]"),
            "\n#[wasm_bindgen(start)]"
        );
    }

    #[test]
    fn skips_license_assets() {
        for asset in ["fonts/OFL.txt", "LICENSE", "assets/notice-third-party.md"] {
            assert!(is_license_asset(asset));
        }
        assert!(!is_license_asset("assets/data.json"));
        assert!(!is_license_asset("scripts/main.js"));
    }

    #[test]
    fn html_sanitizer_allows_comment_urls_and_catches_script_src() {
        let glue_json = serde_json::to_string("// https://rustwasm.github.io/docs\n").unwrap();
        let html = format!("<script>const MP_GLUE_JS = {glue_json};\n</script>");
        let sanitized = strip_html_comments_and_script_comments(&html);
        assert!(!sanitized.contains("https://"));

        let bad = "<html><head><script src=\"https://evil.example/x.js\"></script></head></html>";
        let bad_sanitized = strip_html_comments_and_script_comments(bad);
        assert!(bad_sanitized.contains("https://evil.example/x.js"));
        let css = "body { font: 16px/1.5 sans-serif; } /* https://example.org/license */";
        let css_url = "body { background: url(HTTPS://forbidden.invalid/x); }";
        assert!(contains_external_url_in_js(css));
        for (source, external, script) in [(css, false, true), (css_url, true, true)] {
            assert_eq!(contains_external_url_in_css(source), external);
            for (tag, expected) in [("style", external), ("script", script)] {
                for close in [String::new(), format!("</{tag}>")] {
                    let html = format!("<{tag}>{source}{close}");
                    let cleaned = strip_html_comments_and_script_comments(&html);
                    assert_eq!(cleaned.to_ascii_lowercase().contains("https://"), expected);
                }
            }
        }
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
