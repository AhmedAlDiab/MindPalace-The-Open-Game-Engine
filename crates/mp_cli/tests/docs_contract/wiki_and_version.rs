use super::*;

fn wiki_page_map(script: &str) -> Vec<(String, String)> {
    let start = script
        .find("wiki_target()")
        .expect("wiki sync script keeps a wiki_target() function");
    let body = script[start..]
        .split('}')
        .next()
        .expect("wiki_target() closing brace");
    body.lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            let (source, rest) = trimmed.split_once(") printf '")?;
            let page = rest.split('\'').next()?;
            Some((source.trim().to_owned(), page.to_owned()))
        })
        .collect()
}

fn wiki_slug_map(script: &str) -> Vec<(String, String)> {
    let start = script
        .find("rewrite_wiki_links()")
        .expect("wiki sync script keeps a rewrite_wiki_links() function");
    let body = script[start..]
        .split('}')
        .next()
        .expect("rewrite_wiki_links() closing brace");
    body.lines()
        .filter_map(|line| {
            let trimmed = line.trim();
            let rest = trimmed.strip_prefix("-e 's|\\]\\((docs/)?")?;
            let (raw_file, after_file) = rest.split_once("(#[^)]*)?\\)|](")?;
            let slug = after_file.split("\\2)|").next()?;
            if !raw_file.ends_with("\\.md") {
                return None;
            }
            let file = raw_file.replace("\\.md", ".md");
            Some((file, slug.to_owned()))
        })
        .collect()
}

fn wiki_rewritten_pages(script: &str) -> Vec<String> {
    script
        .lines()
        .find_map(|line| {
            let rest = line.trim().strip_prefix("for name in ")?;
            let list = rest.strip_suffix("; do")?;
            Some(list.split_whitespace().map(str::to_owned).collect())
        })
        .unwrap_or_default()
}

fn workspace_version() -> String {
    let cargo = read(&repo_root().join("Cargo.toml"));
    let mut in_workspace_pkg = false;
    for line in cargo.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('[') {
            in_workspace_pkg = trimmed == "[workspace.package]";
            continue;
        }
        if in_workspace_pkg
            && let Some(rest) = trimmed.strip_prefix("version = \"")
            && let Some(ver) = rest.split('"').next()
        {
            return ver.to_owned();
        }
    }
    panic!("root Cargo.toml missing [workspace.package] version");
}

#[test]
fn every_docs_page_is_mapped_into_the_wiki() {
    let script_path = wiki_script();
    if !script_path.is_file() {
        return;
    }
    let script = read(&script_path);
    let map = wiki_page_map(&script);
    let slugs = wiki_slug_map(&script);
    assert!(!map.is_empty(), "wiki_target() map is empty");
    assert!(!slugs.is_empty(), "rewrite_wiki_links() slug map is empty");

    let mut missing = Vec::new();
    for page in docs_pages() {
        if !map.iter().any(|(source, _)| *source == page) {
            missing.push(format!("page map: {page}"));
        }
        if !slugs.iter().any(|(source, _)| *source == page) {
            missing.push(format!("slug map: {page}"));
        }
    }
    assert!(
        missing.is_empty(),
        "unmapped pages:\n{}",
        missing.join("\n")
    );

    let mut wrong = Vec::new();
    for (source, page) in &map {
        let expected = if source == "README.public.md" {
            "Home.md".to_owned()
        } else {
            match slugs.iter().find(|(file, _)| file == source) {
                Some((_, slug)) => format!("{slug}.md"),
                None => {
                    wrong.push(format!("{source}: no slug"));
                    continue;
                }
            }
        };
        if *page != expected {
            wrong.push(format!("{source}: page {page}, expected {expected}"));
        }
    }
    assert!(
        wrong.is_empty(),
        "page/slug mismatch:\n{}",
        wrong.join("\n")
    );
}

#[test]
fn every_wiki_page_comes_from_docs_and_appears_in_the_sidebar() {
    let script_path = wiki_script();
    if !script_path.is_file() {
        return;
    }
    let script = read(&script_path);
    let map = wiki_page_map(&script);
    let slugs = wiki_slug_map(&script);
    assert!(!map.is_empty(), "wiki_target() map is empty");
    assert!(!slugs.is_empty(), "rewrite_wiki_links() slug map is empty");

    let mut missing = Vec::new();
    for (source, page) in map {
        if !repo_root().join("docs").join(&source).exists() {
            missing.push(format!("{page} <- docs/{source}"));
        }
    }
    for (_, slug) in slugs {
        if !script.contains(&format!("({slug})")) {
            missing.push(format!("sidebar: {slug}"));
        }
    }
    assert!(
        missing.is_empty(),
        "wiki map problems:\n{}",
        missing.join("\n")
    );
}

#[test]
fn sync_wiki_applies_slug_rewrite_to_every_mapped_page() {
    let script_path = wiki_script();
    if !script_path.is_file() {
        return;
    }
    let script = read(&script_path);
    assert!(
        script.contains(
            "rewrite_wiki_links \"$DOCS_DIR/$name\" \"$WIKI_ROOT/$(wiki_target \"$name\")\""
        ),
        "wiki sync script must pipe every mapped page through rewrite_wiki_links"
    );
    assert!(
        !script.contains("cp -p \"$DOCS_DIR/$name\""),
        "wiki sync script must not raw-copy docs pages bypassing link rewriting"
    );
    let rewritten = wiki_rewritten_pages(&script);
    assert!(
        rewritten.iter().any(|p| p == "README.public.md"),
        "rewrite loop missing README.public.md"
    );
    for page in docs_pages() {
        assert!(
            rewritten.contains(&page),
            "rewrite loop missing docs/{page}"
        );
    }
}

#[test]
fn readme_version_matches_workspace_cargo_toml() {
    let version = workspace_version();
    let readme = read(&public_readme().expect("a public README exists"));
    let bold = format!("**v{version}**");
    let reported = format!("reports `{version}`");
    assert!(
        readme.contains(&bold) && readme.contains(&reported),
        "public README must match [workspace.package].version ({version}): expected `{bold}` and `{reported}`"
    );
}

#[test]
fn showcase_images_are_present_non_empty_and_referenced_in_readme() {
    const PNG_MAGIC: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
    let root = repo_root();
    let img_dir = root.join("docs").join("images");
    let readme = read(&public_readme().expect("a public README exists"));
    for name in [
        "obsidian-sanctum.png",
        "lantern-harbor.png",
        "aegis-protocol.png",
    ] {
        let path = img_dir.join(name);
        let bytes = std::fs::read(&path)
            .unwrap_or_else(|e| panic!("missing showcase image {}: {e}", path.display()));
        assert!(
            bytes.len() > 8,
            "showcase image {} is empty",
            path.display()
        );
        assert_eq!(
            &bytes[..8],
            PNG_MAGIC,
            "showcase image {} lacks PNG magic header",
            path.display()
        );
        assert!(
            readme.contains(&format!("docs/images/{name}")),
            "public README must reference docs/images/{name}"
        );
    }
    for stale in ["star-sweeper.png", "hybrid-3d.png"] {
        assert!(
            !img_dir.join(stale).exists(),
            "stale showcase image docs/images/{stale} must be removed"
        );
        assert!(
            !readme.contains(stale),
            "public README must not reference stale showcase image {stale}"
        );
    }
}

#[test]
fn quickstart_doc_is_under_4500_bytes_and_mapped_in_wiki() {
    let qs_path = repo_root().join("docs").join("QUICKSTART.md");
    let raw =
        std::fs::read(&qs_path).unwrap_or_else(|e| panic!("missing {}: {e}", qs_path.display()));
    assert!(
        !raw.is_empty() && raw.len() <= 4_500,
        "docs/QUICKSTART.md must be 1..=4,500 B, got {} B",
        raw.len()
    );
    assert!(
        !raw.contains(&b'\r'),
        "docs/QUICKSTART.md must use LF endings"
    );
    let script_path = wiki_script();
    if !script_path.is_file() {
        return;
    }
    let script = read(&script_path);
    assert!(
        wiki_page_map(&script)
            .iter()
            .any(|(src, dst)| src == "QUICKSTART.md" && dst == "Quickstart.md"),
        "wiki sync script must map QUICKSTART.md -> Quickstart.md"
    );
    assert!(
        wiki_slug_map(&script)
            .iter()
            .any(|(src, slug)| src == "QUICKSTART.md" && slug == "Quickstart"),
        "wiki sync script must rewrite QUICKSTART.md -> Quickstart"
    );
    assert!(
        wiki_rewritten_pages(&script)
            .iter()
            .any(|p| p == "QUICKSTART.md"),
        "wiki sync script rewrite loop must include QUICKSTART.md"
    );
    assert!(
        script.contains("* [Quickstart](Quickstart)"),
        "wiki sync script sidebar must link Quickstart"
    );
}
