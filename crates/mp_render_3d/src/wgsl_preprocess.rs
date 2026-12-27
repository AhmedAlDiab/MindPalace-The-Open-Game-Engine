//! In-memory WGSL `#include` preprocessor with diagnostic source mapping.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Maximum nested `#include` depth before returning [`PreprocessError::IncludeDepthExceeded`].
pub const MAX_INCLUDE_DEPTH: usize = 16;

#[derive(Clone, Debug, PartialEq, Eq)]
/// Preprocess error enumeration.
pub enum PreprocessError {
    /// Invalid path variant.
    InvalidPath {
        /// File.
        file: String,
        /// Line.
        line: u32,
        /// Path.
        path: String,
    },
    /// Missing module variant.
    MissingModule {
        /// File.
        file: String,
        /// Line.
        line: u32,
        /// Path.
        path: String,
    },
    /// Cyclic include variant.
    CyclicInclude {
        /// Path.
        path: String,
    },
    /// Include depth exceeded variant.
    IncludeDepthExceeded {
        /// File.
        file: String,
        /// Line.
        line: u32,
        /// Path.
        path: String,
    },
}

impl fmt::Display for PreprocessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidPath { file, line, path } => {
                write!(f, "{file}:{line}: invalid WGSL include path {path:?}")
            }
            Self::MissingModule { file, line, path } => {
                write!(f, "{file}:{line}: missing WGSL include module {path:?}")
            }
            Self::CyclicInclude { path } => {
                write!(f, "cyclic WGSL include detected for {path:?}")
            }
            Self::IncludeDepthExceeded { file, line, path } => {
                write!(
                    f,
                    "{file}:{line}: WGSL include depth exceeded {MAX_INCLUDE_DEPTH} at {path:?}"
                )
            }
        }
    }
}

impl std::error::Error for PreprocessError {}

/// Contiguous expanded lines mapped back to an original source file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceSpan {
    /// Expanded start line.
    pub expanded_start_line: u32,
    /// Line count.
    pub line_count: u32,
    /// File.
    pub file: String,
    /// Orig start line.
    pub orig_start_line: u32,
}
#[derive(Clone, Debug, PartialEq, Eq)]
/// Source location.
pub struct SourceLocation {
    /// File.
    pub file: String,
    /// Line.
    pub line: u32,
}
impl fmt::Display for SourceLocation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.file, self.line)
    }
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
/// WGSL source map.
pub struct WgslSourceMap {
    spans: Vec<SourceSpan>,
}

impl WgslSourceMap {
    /// Spans.
    pub fn spans(&self) -> &[SourceSpan] {
        &self.spans
    }

    fn push_line(&mut self, expanded_line: u32, file: &str, orig_line: u32) {
        if let Some(last) = self.spans.last_mut()
            && last.file == file
            && last.expanded_start_line + last.line_count == expanded_line
            && last.orig_start_line + last.line_count == orig_line
        {
            last.line_count += 1;
            return;
        }
        self.spans.push(SourceSpan {
            expanded_start_line: expanded_line,
            line_count: 1,
            file: file.to_owned(),
            orig_start_line: orig_line,
        });
    }

    /// Resolve a 1-based expanded line number via binary search (`O(log S)`).
    pub fn resolve(&self, expanded_line: u32) -> Option<SourceLocation> {
        if expanded_line == 0 || self.spans.is_empty() {
            return None;
        }
        let idx = self
            .spans
            .partition_point(|s| s.expanded_start_line <= expanded_line);
        let span = self.spans.get(idx.checked_sub(1)?)?;
        let offset = expanded_line - span.expanded_start_line;
        if offset < span.line_count {
            Some(SourceLocation {
                file: span.file.clone(),
                line: span.orig_start_line + offset,
            })
        } else {
            None
        }
    }

    /// Rewrite compiler diagnostic references (`wgsl:L:C`, `:L:C`, `line L`)
    /// back to `original_file:original_line` when present in this source map.
    pub fn remap_diagnostic(&self, raw: &str) -> String {
        let mut out = String::with_capacity(raw.len() + 32);
        for line in raw.split_inclusive('\n') {
            match self.remap_line(line) {
                Some(mapped) => out.push_str(&mapped),
                None => out.push_str(line),
            }
        }
        out
    }

    fn remap_line(&self, text: &str) -> Option<String> {
        for needle in ["wgsl:", "line "] {
            if let Some(pos) = text.find(needle)
                && let Some((num, rest)) = parse_leading_u32(&text[pos + needle.len()..])
                && let Some(loc) = self.resolve(num)
            {
                return Some(format!("{}{loc}{rest}", &text[..pos]));
            }
        }
        if let Some(pos) = text.find(':')
            && let Some((num, rest)) = parse_leading_u32(&text[pos + 1..])
            && rest.starts_with(':')
            && let Some(loc) = self.resolve(num)
        {
            return Some(format!("{}{loc}{rest}", &text[..pos]));
        }
        None
    }
}

/// Result of preprocessing a root WGSL shader module.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PreprocessedWgsl {
    /// Source.
    pub source: String,
    /// Source map.
    pub source_map: WgslSourceMap,
}

/// In-memory WGSL `#include` preprocessor (zero filesystem I/O, wasm-safe).
#[derive(Clone, Debug, Default)]
pub struct WgslPreprocessor {
    modules: BTreeMap<String, String>,
}

impl WgslPreprocessor {
    /// Create a new instance.
    pub fn new() -> Self {
        Self::default()
    }

    /// Register or replace a virtual WGSL module under `name`.
    pub fn register(&mut self, name: impl Into<String>, source: impl Into<String>) {
        self.modules.insert(name.into(), source.into());
    }

    /// Expand `#include "path.wgsl"` directives starting from `root_name`.
    pub fn preprocess(
        &self,
        root_name: &str,
        root_source: &str,
    ) -> Result<PreprocessedWgsl, PreprocessError> {
        let mut source = String::with_capacity(root_source.len() + 256);
        let mut source_map = WgslSourceMap::default();
        let mut out_line = 1_u32;
        let mut included = BTreeSet::new();
        let mut stack = vec![root_name.to_owned()];
        self.expand_source(
            root_name,
            root_source,
            0,
            &mut included,
            &mut stack,
            &mut source,
            &mut source_map,
            &mut out_line,
        )?;
        Ok(PreprocessedWgsl { source, source_map })
    }

    #[allow(clippy::too_many_arguments)]
    fn expand_source(
        &self,
        file: &str,
        content: &str,
        depth: usize,
        included: &mut BTreeSet<String>,
        stack: &mut Vec<String>,
        out: &mut String,
        map: &mut WgslSourceMap,
        out_line: &mut u32,
    ) -> Result<(), PreprocessError> {
        for (idx, raw_line) in content.lines().enumerate() {
            let orig_line = idx as u32 + 1;
            if let Some(inc_path) = parse_include(raw_line) {
                if !is_safe_include_path(inc_path) {
                    return Err(PreprocessError::InvalidPath {
                        file: file.to_owned(),
                        line: orig_line,
                        path: inc_path.to_owned(),
                    });
                }
                if depth >= MAX_INCLUDE_DEPTH {
                    return Err(PreprocessError::IncludeDepthExceeded {
                        file: file.to_owned(),
                        line: orig_line,
                        path: inc_path.to_owned(),
                    });
                }
                if stack.iter().any(|s| s == inc_path) {
                    return Err(PreprocessError::CyclicInclude {
                        path: inc_path.to_owned(),
                    });
                }
                let Some(inc_src) = self.modules.get(inc_path) else {
                    return Err(PreprocessError::MissingModule {
                        file: file.to_owned(),
                        line: orig_line,
                        path: inc_path.to_owned(),
                    });
                };
                if included.insert(inc_path.to_owned()) {
                    stack.push(inc_path.to_owned());
                    self.expand_source(
                        inc_path,
                        inc_src,
                        depth + 1,
                        included,
                        stack,
                        out,
                        map,
                        out_line,
                    )?;
                    stack.pop();
                }
                continue;
            }
            out.push_str(raw_line);
            out.push('\n');
            map.push_line(*out_line, file, orig_line);
            *out_line += 1;
        }
        Ok(())
    }
}

fn parse_include(line: &str) -> Option<&str> {
    let rest = line.trim().strip_prefix("#include")?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    let trailing = rest[end + 1..].trim();
    if trailing.is_empty() || trailing.starts_with("//") {
        Some(&rest[..end])
    } else {
        None
    }
}

fn is_safe_include_path(path: &str) -> bool {
    !path.is_empty()
        && !path.starts_with('/')
        && !path.contains('\\')
        && !path.contains(':')
        && path.split('/').all(|seg| !seg.is_empty() && seg != "..")
}

fn parse_leading_u32(s: &str) -> Option<(u32, &str)> {
    let end = s.bytes().take_while(|b| b.is_ascii_digit()).count();
    if end == 0 {
        return None;
    }
    let val = s[..end].parse::<u32>().ok()?;
    Some((val, &s[end..]))
}

#[cfg(test)]
#[path = "wgsl_preprocess_tests.rs"]
mod tests;
