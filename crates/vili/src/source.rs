//! Source files, byte spans and diagnostics.
//!
//! Diagnostics print in the official compiler's shape, `path(line:col) Error: message`,
//! with the category in brackets so tests can compare categories (decision D10:
//! equivalent positions and categories, not identical wording).

use std::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Span {
    pub lo: u32,
    pub hi: u32,
}

impl Span {
    pub fn new(lo: usize, hi: usize) -> Span {
        Span { lo: lo as u32, hi: hi as u32 }
    }
    pub fn to(self, other: Span) -> Span {
        Span { lo: self.lo.min(other.lo), hi: self.hi.max(other.hi) }
    }
}

#[derive(Clone, Debug, Default)]
pub struct SourceFile {
    /// The file, or for a package the directory.
    pub path: String,
    pub text: String,
    line_starts: Vec<u32>,
    /// For a package: (offset, path) of each file in `text`, in order (M3B).
    parts: Vec<(u32, String)>,
}

impl SourceFile {
    pub fn new(path: String, text: String) -> SourceFile {
        let parts = vec![(0, path.clone())];
        Self::with_parts(path, text, parts)
    }

    /// The files of one package, concatenated in order (each followed by a newline);
    /// diagnostics name the file and position within it.
    pub fn package(dir: String, files: Vec<(String, String)>) -> SourceFile {
        let mut text = String::new();
        let mut parts = Vec::new();
        for (path, t) in files {
            parts.push((text.len() as u32, path));
            text.push_str(&t);
            text.push('\n');
        }
        Self::with_parts(dir, text, parts)
    }

    /// From text already concatenated as [`Self::package`] does: `parts` are the files'
    /// start offsets and paths (M5.5: the loader no longer copies the program text again).
    pub fn with_parts(path: String, text: String, parts: Vec<(u32, String)>) -> SourceFile {
        let mut line_starts = Vec::with_capacity(text.len() / 32);
        line_starts.push(0u32);
        // By chunks of 8 bytes: most hold no newline.
        let bytes = text.as_bytes();
        let mut i = 0;
        while i + 8 <= bytes.len() {
            let w = u64::from_le_bytes(bytes[i..i + 8].try_into().unwrap());
            // Bytes equal to '\n' (0x0a) become zero.
            let x = w ^ 0x0a0a_0a0a_0a0a_0a0a;
            if (x.wrapping_sub(0x0101_0101_0101_0101) & !x & 0x8080_8080_8080_8080) != 0 {
                for (k, &b) in bytes[i..i + 8].iter().enumerate() {
                    if b == b'\n' {
                        line_starts.push((i + k) as u32 + 1);
                    }
                }
            }
            i += 8;
        }
        for (k, &b) in bytes[i..].iter().enumerate() {
            if b == b'\n' {
                line_starts.push((i + k) as u32 + 1);
            }
        }
        SourceFile { path, text, line_starts, parts }
    }

    /// Offsets where each file of the package begins (for `parser::parse_package`).
    pub fn file_starts(&self) -> Vec<u32> {
        self.parts.iter().map(|p| p.0).collect()
    }

    /// The file containing `offset` (index into the files, its path) and the byte offset
    /// within that file (M4: `-export-semantics` comparison).
    pub fn file_offset(&self, offset: u32) -> (usize, &str, u32) {
        let k = self.parts.partition_point(|p| p.0 <= offset).max(1) - 1;
        (k, &self.parts[k].1, offset - self.parts[k].0)
    }

    /// The paths of the files, in order.
    pub fn file_paths(&self) -> impl Iterator<Item = &str> {
        self.parts.iter().map(|p| p.1.as_str())
    }

    /// The file containing `offset` and the 1-based line and column within it.
    pub fn locate(&self, offset: u32) -> (&str, u32, u32) {
        let k = self.parts.partition_point(|p| p.0 <= offset).max(1) - 1;
        let (start, path) = (&self.parts[k].0, &self.parts[k].1);
        let (l, c) = self.line_col(offset);
        let (l0, _) = self.line_col(*start);
        (path, l - l0 + 1, c)
    }

    /// 1-based line and column (column counts bytes, like the official compiler for ASCII).
    pub fn line_col(&self, offset: u32) -> (u32, u32) {
        let line = match self.line_starts.binary_search(&offset) {
            Ok(i) => i,
            Err(i) => i - 1,
        };
        (line as u32 + 1, offset - self.line_starts[line] + 1)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Category {
    Syntax,
    Undeclared,
    Redeclared,
    TypeMismatch,
    ConstOverflow,
    ArgCount,
    NotAssignable,
    MissingReturn,
    InvalidOp,
    ShiftSigned,
    DivByZeroConst,
    Branch,
    Unsupported,
    Io,
    /// A broken compiler invariant, reported instead of a crash (M4: fallible lowering).
    Internal,
}

impl Category {
    pub fn name(self) -> &'static str {
        match self {
            Category::Syntax => "syntax",
            Category::Undeclared => "undeclared",
            Category::Redeclared => "redeclared",
            Category::TypeMismatch => "type-mismatch",
            Category::ConstOverflow => "const-overflow",
            Category::ArgCount => "arg-count",
            Category::NotAssignable => "not-assignable",
            Category::MissingReturn => "missing-return",
            Category::InvalidOp => "invalid-op",
            Category::ShiftSigned => "shift-signed",
            Category::DivByZeroConst => "div-by-zero-const",
            Category::Branch => "branch",
            Category::Unsupported => "unsupported",
            Category::Internal => "internal-error",
            Category::Io => "io",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diag {
    pub span: Span,
    pub cat: Category,
    pub msg: String,
}

impl Diag {
    pub fn new(span: Span, cat: Category, msg: impl Into<String>) -> Diag {
        Diag { span, cat, msg: msg.into() }
    }
    pub fn render(&self, file: &SourceFile) -> String {
        let (path, l, c) = file.locate(self.span.lo);
        format!("{path}({l}:{c}) Error: [{}] {}", self.cat.name(), self.msg)
    }
}

impl fmt::Display for Diag {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "[{}] {}", self.cat.name(), self.msg)
    }
}

pub type PResult<T> = Result<T, Diag>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_starts_match_a_byte_scan() {
        // Newlines at every position of 8-byte chunks, runs of them, and non-ASCII bytes.
        let mut texts: Vec<String> = vec![String::new(), "\n".into(), "abc".into(), "\n\n\n\n\n\n\n\n\n".into(), "é\nü\u{feff}\nx".into()];
        for n in 0..40 {
            texts.push((0..n).map(|i| if i % 7 == 3 || i % 11 == 0 { '\n' } else { (b'a' + (i % 26) as u8) as char }).collect());
        }
        for t in texts {
            let naive: Vec<u32> = std::iter::once(0).chain(t.bytes().enumerate().filter(|&(_, b)| b == b'\n').map(|(i, _)| i as u32 + 1)).collect();
            assert_eq!(SourceFile::with_parts("p".into(), t.clone(), vec![(0, "p".into())]).line_starts, naive, "{t:?}");
        }
    }

    #[test]
    fn package_positions_name_the_file() {
        let f = SourceFile::package("pkg".into(), vec![("a.odin".into(), "package p\nx :: 1".into()), ("b.odin".into(), "package p\n\n  y :: 2\n".into())]);
        assert_eq!(f.file_starts(), vec![0, 17]);
        assert_eq!(f.locate(10), ("a.odin", 2, 1));
        let y = f.text.find("y ::").unwrap() as u32;
        assert_eq!(f.locate(y), ("b.odin", 3, 3));
        let single = SourceFile::new("s.odin".into(), "a\nbc".into());
        assert_eq!(single.locate(3), ("s.odin", 2, 2));
    }
}
