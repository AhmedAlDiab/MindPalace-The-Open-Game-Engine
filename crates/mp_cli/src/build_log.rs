//! Captured Gradle output: one exclusive log per build, plain-text excerpts.
//!
//! With `--json` the build's stdout must carry only the structured report, so
//! Gradle's streams are redirected to a file. Two builds must never share that
//! file, and the excerpt handed back to an agent must be plain text: Gradle
//! writes ANSI colour codes and rewrites progress lines with `\r`.

use std::path::PathBuf;

thread_local! {
    /// Temp log of the most recent quiet Gradle run (json mode only).
    static BUILD_LOG: std::cell::RefCell<Option<PathBuf>> =
        const { std::cell::RefCell::new(None) };
}

/// Remember the log file of the build that is running.
pub fn remember(path: PathBuf) {
    BUILD_LOG.with(|cell| *cell.borrow_mut() = Some(path));
}

/// Take the captured log path of the last quiet Gradle run, if any.
pub fn take() -> Option<PathBuf> {
    BUILD_LOG.with(|cell| cell.borrow_mut().take())
}

/// Create a log file that no other build can be writing to.
///
/// Each call gets its own directory: `create_dir` is atomic, so a second build
/// (or a recycled process id) can never append to — or read — another build's
/// log. `tag` keeps the path readable in a report (`apk`, `aab`).
pub fn create(tag: &str) -> std::io::Result<(std::fs::File, PathBuf)> {
    let base = std::env::temp_dir().join(format!("mp-build-{}-{tag}", std::process::id()));
    for attempt in 0..64 {
        let directory = if attempt == 0 {
            base.clone()
        } else {
            PathBuf::from(format!("{}-{attempt}", base.display()))
        };
        match std::fs::create_dir(&directory) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
        let path = directory.join("gradle.log");
        let file = std::fs::File::create(&path)?;
        return Ok((file, path));
    }
    Err(std::io::Error::new(
        std::io::ErrorKind::AlreadyExists,
        format!("no free build-log directory for {}", base.display()),
    ))
}

/// Strip terminal control sequences from a captured log line.
///
/// A progress line overwrites itself with `\r`, so only the last segment is
/// visible; ANSI CSI (`\x1b[…m`) and OSC (`\x1b]…`) sequences are removed, and
/// any control character except a tab is dropped. The result is safe to put in
/// JSON and to paste into a bug report.
pub fn sanitize_line(line: &str) -> String {
    // A trailing `\r` is a line terminator, not a progress rewrite.
    let visible = line
        .trim_end_matches('\r')
        .rsplit('\r')
        .next()
        .unwrap_or_default();
    let mut out = String::with_capacity(visible.len());
    let mut chars = visible.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch != '\u{1b}' {
            if !ch.is_control() || ch == '\t' {
                out.push(ch);
            }
            continue;
        }
        match chars.next() {
            // CSI: parameters, then one final byte in `@..=~`.
            Some('[') => {
                for next in chars.by_ref() {
                    if ('@'..='~').contains(&next) {
                        break;
                    }
                }
            }
            // OSC: terminated by BEL or by ST (`ESC \`).
            Some(']') => {
                while let Some(next) = chars.next() {
                    if next == '\u{7}' {
                        break;
                    }
                    if next == '\u{1b}' && chars.peek() == Some(&'\\') {
                        chars.next();
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    out.trim_end().to_owned()
}

/// Bounded root-cause excerpt lines from a build log (≤20 lines, ≤300 chars).
pub fn error_excerpt(log_text: &str) -> Vec<String> {
    let markers = [
        "error:",
        "FAILURE:",
        "What went wrong",
        "Caused by",
        "> Task",
        "Execution failed",
        "BUILD FAILED",
    ];
    let mut picked: Vec<String> = log_text
        .lines()
        .filter(|line| markers.iter().any(|marker| line.contains(marker)))
        .map(sanitize_line)
        .map(|line| line.chars().take(300).collect::<String>())
        .map(|line| line.trim_end().to_owned())
        .filter(|line| !line.is_empty())
        .collect();
    picked.dedup();
    picked.truncate(20);
    picked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ansi_colour_codes_are_removed() {
        assert_eq!(
            sanitize_line("\u{1b}[1;31mFAILURE: Build failed\u{1b}[0m"),
            "FAILURE: Build failed"
        );
        // OSC with a BEL terminator, and one with an ST terminator.
        assert_eq!(sanitize_line("\u{1b}]0;title\u{7}text"), "text");
        assert_eq!(sanitize_line("\u{1b}]8;;url\u{1b}\\link"), "link");
    }

    #[test]
    fn progress_rewrites_keep_the_last_segment() {
        assert_eq!(
            sanitize_line("Downloading 10%\rDownloading 55%\r100%"),
            "100%"
        );
        // A carriage return alone is not visible text.
        assert_eq!(sanitize_line("done\r"), "done");
    }

    #[test]
    fn other_control_characters_are_dropped() {
        assert_eq!(sanitize_line("a\u{0}b\u{8}c"), "abc");
        assert_eq!(sanitize_line("col1\tcol2"), "col1\tcol2");
        assert_eq!(sanitize_line("trailing   "), "trailing");
    }

    #[test]
    fn excerpts_are_bounded_and_deduplicated() {
        let long = format!("error: {}", "x".repeat(400));
        let log = format!(
            "\u{1b}[31mFAILURE: Build failed\u{1b}[0m\n{long}\n{line}\n{line}\nnoise\n",
            line = "> Task :app:compileDebugKotlin FAILED"
        );
        let excerpt = error_excerpt(&log);
        assert_eq!(excerpt.len(), 3, "{excerpt:?}");
        assert_eq!(excerpt[0], "FAILURE: Build failed");
        assert!(excerpt[1].chars().count() <= 300);
        assert!(!excerpt.iter().any(|line| line.contains("noise")));
        assert!(
            !excerpt.iter().any(|line| line.contains('\u{1b}')),
            "no escape sequence may survive: {excerpt:?}"
        );
    }

    #[test]
    fn each_build_gets_its_own_log_file() {
        let (first_file, first_path) = create("test-exclusive").expect("first log");
        let (second_file, second_path) = create("test-exclusive").expect("second log");
        assert_ne!(first_path, second_path, "two builds must not share a log");
        // Both handles are writable and independent.
        use std::io::Write;
        let mut first = first_file;
        let mut second = second_file;
        first.write_all(b"first").expect("write first");
        second.write_all(b"second").expect("write second");
        drop((first, second));
        assert_eq!(std::fs::read(&first_path).unwrap(), b"first");
        assert_eq!(std::fs::read(&second_path).unwrap(), b"second");
        let _ = std::fs::remove_dir_all(first_path.parent().unwrap());
        let _ = std::fs::remove_dir_all(second_path.parent().unwrap());
    }

    #[test]
    fn a_remembered_log_is_taken_once() {
        remember(PathBuf::from("x.log"));
        assert_eq!(take(), Some(PathBuf::from("x.log")));
        assert_eq!(take(), None, "a report must not reuse a stale log");
    }
}
