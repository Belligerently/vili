//! Vili: an independent Odin compiler written in Rust (experimental; M1 language subset).
//!
//! Pipeline: [`lexer`] → [`parser`] → [`check`] (resolution + type checking) →
//! [`lower`] (OIR) → `oir::verify` → backend (`codegen_native`, or the temporary
//! `codegen_cranelift`) → system linker.

pub mod abi;
pub mod ast;
pub mod bignum;
pub mod check;
pub mod floatbits;
pub mod host;
pub mod intern;
pub mod lexer;
pub mod loader;
pub mod lower;
pub mod parser;
pub mod semantics;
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

/// Parse, check, lower and verify one source file, or the files of one package (a
/// directory), with the packages it imports. Errors are rendered diagnostics.
pub fn frontend(path: &Path, t: &mut Timer) -> Result<Frontend, String> {
    frontend_with(path, &loader::LoadOptions::new(false), t)
}

/// Load and check a program and export its name resolution (M4: the comparison with the
/// official `-export-semantics`, see [`semantics`]).
pub fn export_uses(path: &Path, opts: &loader::LoadOptions) -> Result<String, String> {
    let prog = loader::load(path, opts)?;
    let info = check::ProgramInfo::of(&prog);
    let ck = check::check_program(&prog.ast, &info).map_err(|d| d.render(&prog.source))?;
    Ok(semantics::export(&prog.ast, &ck, &prog.source))
}

/// [`frontend`] with explicit load options (M4: runtime mode).
pub fn frontend_with(path: &Path, opts: &loader::LoadOptions, t: &mut Timer) -> Result<Frontend, String> {
    let prog = loader::load(path, opts)?;
    t.lap("parse");
    let file = &prog.source;
    let render = |d: Diag, file: &SourceFile| d.render(file);
    let info = check::ProgramInfo::of(&prog);
    let mut ck = check::check_program(&prog.ast, &info).map_err(|d| render(d, file))?;
    t.lap("check");
    let module = lower::lower(&prog.ast, &mut ck).map_err(|d| render(d, file))?;
    t.lap("lower");
    let module = oir::verify::verify(module).map_err(|errs| {
        let msgs: Vec<String> = errs.iter().map(|e| format!("{}: {}", e.func, e.msg)).collect();
        format!("internal compiler error: OIR verification failed:\n{}", msgs.join("\n"))
    })?;
    t.lap("verify");
    let dir = if path.is_dir() { path } else { path.parent().unwrap_or(Path::new(".")) };
    let foreign_objects = ck.foreign_libs.iter().filter(|p| !p.starts_with("system:")).map(|p| dir.join(p)).collect();
    Ok(Frontend { file: prog.source, module, foreign_objects })
}
