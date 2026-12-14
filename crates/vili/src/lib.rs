//! Vili: an independent Odin compiler written in Rust (experimental; M1 language subset).
//!
//! Pipeline: [`lexer`] → [`parser`] → [`check`] (resolution + type checking) →
//! [`lower`] (OIR) → `oir::verify` → backend (`codegen_native`, or the temporary
//! `codegen_cranelift`) → system linker.

pub mod ast;
pub mod bignum;
pub mod check;
pub mod host;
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

/// Parse, check, lower and verify one source file. Errors are rendered diagnostics.
pub fn frontend(path: &Path, t: &mut Timer) -> Result<Frontend, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}(1:1) Error: [io] {e}", path.display()))?;
    let file = SourceFile::new(path.display().to_string(), text);
    t.lap("read");
    let render = |d: Diag, file: &SourceFile| d.render(file);
    let ast = parser::parse_file(&file.text).map_err(|d| render(d, &file))?;
    t.lap("parse");
    let ck = check::check(&ast).map_err(|d| render(d, &file))?;
    t.lap("check");
    let module = lower::lower(&ast, &ck);
    t.lap("lower");
    let module = oir::verify::verify(module).map_err(|errs| {
        let msgs: Vec<String> = errs.iter().map(|e| format!("{}: {}", e.func, e.msg)).collect();
        format!("internal compiler error: OIR verification failed:\n{}", msgs.join("\n"))
    })?;
    t.lap("verify");
    let dir = path.parent().unwrap_or(Path::new("."));
    let foreign_objects = ck.foreign_libs.iter().filter(|p| !p.starts_with("system:")).map(|p| dir.join(p)).collect();
    Ok(Frontend { file, module, foreign_objects })
}
