//! Own a private, short-lived mirror. Only write files discovered by the CLI.

use std::fs::{self, DirBuilder, File};
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use mp_script::MP_API_DECLARATION;

use super::lex::line_number;

pub(super) struct Stage(pub(super) PathBuf);

impl Stage {
    pub(super) fn create() -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let builder = DirBuilder::new();
        #[cfg(unix)]
        let builder = {
            use std::os::unix::fs::DirBuilderExt;
            let mut builder = builder;
            builder.mode(0o700);
            builder
        };
        let temp = std::env::temp_dir();
        for _ in 0..128 {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = temp.join(format!("mp-luau-{}-{id}", std::process::id()));
            match builder.create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
        Err(io::ErrorKind::AlreadyExists.into())
    }

    pub(super) fn write(&self, name: &str, source: &str, first: usize) -> io::Result<LineMap> {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().expect("script has a parent"))?;
        let mut file = File::create_new(path)?;
        let (prefix, body) = source.split_at(first);
        let start = prefix.rfind('\n').map_or(0, |i| i + 1);
        // A long comment can end on the same line as the first statement.
        // In that case split the line after the comment, not inside it.
        let split = !prefix[start..].trim().is_empty();
        let line = line_number(source, first);
        if split {
            writeln!(file, "{prefix}")?;
        } else {
            file.write_all(&prefix.as_bytes()[..start])?;
        }
        let declaration = MP_API_DECLARATION.trim_end();
        writeln!(file, "{declaration}")?;
        if !split {
            file.write_all(&prefix.as_bytes()[start..])?;
        }
        file.write_all(body.as_bytes())?;
        Ok(LineMap {
            original: line,
            injected: line + u32::from(split),
            body: line + u32::from(split) + declaration.lines().count() as u32,
            // Ordinary indentation was copied back above. Only a split after
            // an inline comment removes bytes before the first body token.
            first_body_offset: if split { (first - start) as u32 } else { 0 },
        })
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub(super) struct LineMap {
    original: u32,
    injected: u32,
    body: u32,
    first_body_offset: u32,
}

impl LineMap {
    pub(super) fn original_column(&self, staged_line: u32, col: u32) -> u32 {
        if staged_line == self.body {
            col.saturating_add(self.first_body_offset)
        } else {
            col
        }
    }

    /// None denotes the engine declaration, never a user source line.
    pub(super) fn original(&self, line: u32) -> Option<u32> {
        if line < self.injected {
            Some(line)
        } else if line < self.body {
            None
        } else {
            Some(line - self.body + self.original)
        }
    }
}
