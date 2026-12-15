//! Vili: an independent Odin compiler written in Rust (experimental; M1 language subset).
//!
//! Pipeline: [`lexer`] → [`parser`] → [`check`] (resolution + type checking) →
//! [`lower`] (OIR) → `oir::verify` → backend (`codegen_native`, or the temporary
//! `codegen_cranelift`) → system linker.

pub mod abi;
pub mod ast;
pub mod bignum;
pub mod check;
pub mod host;
pub mod intern;
pub mod lexer;
pub mod lower;
pub mod parser;
pub mod source;
pub mod sys;
pub mod types;

use source::{Diag, SourceFile};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Stack size for any thread that runs the frontend (parse → check → lower → verify).
/// The parser's nesting limits bound every recursive pass; `tests/limits.rs` runs the
/// worst cases at those limits on exactly this much stack in an unoptimized build.
/// Measured requirement (2026-12-13): 48–56 MiB unoptimized, 4–8 MiB optimized.
/// Only touched pages become resident, so the reservation itself costs no memory.
pub const FRONTEND_STACK: usize = 128 << 20;

/// Wall time and instructions retired by one compiler phase.
#[derive(Clone, Debug)]
pub struct Phase {
    pub name: &'static str,
    pub ns: u64,
    pub instructions: u64,
}

/// Records consecutive phases.
pub struct Timer {
    pub phases: Vec<Phase>,
    last: Instant,
    last_instr: u64,
}

impl Default for Timer {
    fn default() -> Self {
        Self::new()
    }
}

impl Timer {
    pub fn new() -> Timer {
        Timer { phases: Vec::new(), last: Instant::now(), last_instr: sys::usage().instructions }
    }
    pub fn lap(&mut self, name: &'static str) {
        let now = Instant::now();
        let instr = sys::usage().instructions;
        self.phases.push(Phase { name, ns: now.duration_since(self.last).as_nanos() as u64, instructions: instr.saturating_sub(self.last_instr) });
        self.last = now;
        self.last_instr = instr;
    }
}

/// Result of the frontend: a verified OIR module plus what the linker needs.
pub struct Frontend {
    pub file: SourceFile,
    pub module: oir::verify::Verified,
    /// Object files and archives named by `foreign import`, resolved relative to the source.
    pub foreign_objects: Vec<PathBuf>,
}

/// OS and architecture names of upstream's file-name suffixes (`foo_windows.odin`,
/// `foo_linux_amd64.odin`; `get_target_os_from_string`/`get_target_arch_from_string`).
const TARGET_SUFFIXES: [&str; 19] = [
    "windows",
    "darwin",
    "linux",
    "essence",
    "freebsd",
    "haiku",
    "openbsd",
    "netbsd",
    "wasi",
    "js",
    "orca",
    "freestanding",
    "amd64",
    "i386",
    "arm32",
    "arm64",
    "wasm32",
    "wasm64p32",
    "riscv64",
];

/// Read the input: one file, or a directory holding one package (M3B minimal multi-file
/// support). A package is every `.odin` file in the directory, in file-name order, except
/// `.`-prefixed files (as upstream). Upstream also selects files by `_os`/`_arch` name
/// suffixes; Vili refuses such files instead of choosing (unsupported, never a silent
/// difference).
fn read_source(path: &Path) -> Result<SourceFile, String> {
    let io = |p: &Path, e: std::io::Error| format!("{}(1:1) Error: [io] {e}", p.display());
    if !path.is_dir() {
        let text = std::fs::read_to_string(path).map_err(|e| io(path, e))?;
        return Ok(SourceFile::new(path.display().to_string(), text));
    }
    let mut names: Vec<PathBuf> = std::fs::read_dir(path)
        .map_err(|e| io(path, e))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == "odin") && p.is_file())
        .filter(|p| !p.file_name().unwrap().to_string_lossy().starts_with('.'))
        .collect();
    names.sort();
    if names.is_empty() {
        return Err(format!("{}(1:1) Error: [io] no .odin files in the directory", path.display()));
    }
    let mut files = Vec::new();
    for p in names {
        let stem = p.file_stem().unwrap().to_string_lossy().to_string();
        let parts: Vec<&str> = stem.split('_').collect();
        if parts.len() > 1 && parts[1..].iter().rev().take(2).any(|w| TARGET_SUFFIXES.contains(w)) {
            return Err(format!("{}(1:1) Error: [unsupported] files selected by an OS or architecture name suffix are not supported by Vili yet", p.display()));
        }
        let text = std::fs::read_to_string(&p).map_err(|e| io(&p, e))?;
        files.push((p.display().to_string(), text));
    }
    Ok(SourceFile::package(path.display().to_string(), files))
}

/// Parse, check, lower and verify one source file, or the files of one package (a
/// directory). Errors are rendered diagnostics.
pub fn frontend(path: &Path, t: &mut Timer) -> Result<Frontend, String> {
    let file = read_source(path)?;
    t.lap("read");
    let render = |d: Diag, file: &SourceFile| d.render(file);
    let ast = parser::parse_package(&file.text, &file.file_starts()).map_err(|d| render(d, &file))?;
    t.lap("parse");
    let mut ck = check::check(&ast).map_err(|d| render(d, &file))?;
    t.lap("check");
    let module = lower::lower(&ast, &mut ck);
    t.lap("lower");
    let module = oir::verify::verify(module).map_err(|errs| {
        let msgs: Vec<String> = errs.iter().map(|e| format!("{}: {}", e.func, e.msg)).collect();
        format!("internal compiler error: OIR verification failed:\n{}", msgs.join("\n"))
    })?;
    t.lap("verify");
    let dir = if path.is_dir() { path } else { path.parent().unwrap_or(Path::new(".")) };
    let foreign_objects = ck.foreign_libs.iter().filter(|p| !p.starts_with("system:")).map(|p| dir.join(p)).collect();
    Ok(Frontend { file, module, foreign_objects })
}
