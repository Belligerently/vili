//! Vili: an independent Odin compiler written in Rust (alpha; a subset of Odin, see
//! docs/release/COMPATIBILITY.md).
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
    /// Linker arguments for `foreign import "system:..."` libraries (`-lz`, `-framework X`).
    pub system_link_args: Vec<String>,
    /// Every compile-time file access (`#load`, `#exists`, `#load_directory`; M7), absent
    /// paths included, for `-export-dependencies` and future incremental builds.
    pub file_deps: Vec<check::FileDep>,
    /// Rendered warnings (`path(line:col) Warning: message`; M7).
    pub warnings: Vec<String>,
}

/// The linker arguments for `system:` foreign libraries on darwin, as upstream's
/// `linker.cpp` gives them (M5.5; Vili linked none, so only libSystem's symbols resolved):
/// libSystem itself (`System`, `System.framework`, `c`) is linked by default and skipped;
/// `X.framework` is `-framework X`; `libX.dylib` without a directory is `-lX`; another `.a`,
/// `.o` or `.dylib` is passed as written; any other name is `-lNAME`. Duplicates are dropped.
pub fn system_link_args<'a>(libs: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for lib in libs.into_iter().filter_map(|l| l.strip_prefix("system:")) {
        if seen.contains(&lib) || matches!(lib, "System" | "System.framework" | "c") {
            continue;
        }
        seen.push(lib);
        if let Some(name) = lib.strip_suffix(".framework") {
            out.extend(["-framework".to_string(), name.to_string()]);
        } else if lib.ends_with(".a") || lib.ends_with(".o") || lib.ends_with(".dylib") {
            let has_dir = lib.contains('/') || lib.contains('\\');
            match lib.strip_suffix(".dylib").and_then(|n| n.strip_prefix("lib")) {
                Some(name) if !has_dir => out.push(format!("-l{name}")),
                _ => out.push(lib.to_string()),
            }
        } else {
            out.push(format!("-l{lib}"));
        }
    }
    out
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
    // `--check-all` (M5.5): report every declaration that could not be checked.
    if !ck.unchecked.is_empty() {
        let mut out: Vec<String> = ck.unchecked.iter().map(|d| render(d.clone(), file)).collect();
        out.push(format!(
            "vili: --check-all: {} declaration(s) use features that Vili does not support yet; they and the declarations that depend on them were not checked",
            ck.unchecked.len()
        ));
        return Err(out.join("\n"));
    }
    let module = lower::lower(&prog.ast, &mut ck).map_err(|d| render(d, file))?;
    t.lap("lower");
    // A debugging aid: `VILI_DEBUG_OIR=PATH` writes the OIR before it is verified.
    if let Some(p) = std::env::var_os("VILI_DEBUG_OIR") {
        let _ = std::fs::write(p, oir::print::module_str(&module));
    }
    let module = oir::verify::verify(module).map_err(|errs| {
        let msgs: Vec<String> = errs.iter().map(|e| format!("{}: {}", e.func, e.msg)).collect();
        format!("internal compiler error: OIR verification failed:\n{}", msgs.join("\n"))
    })?;
    t.lap("verify");
    let dir = if path.is_dir() { path } else { path.parent().unwrap_or(Path::new(".")) };
    // Relative to the declaring file's directory when the checker knew it, else to the input's.
    // A relative path is given as `./PATH`, so it is never read as a clang option or an
    // `@` response file.
    let foreign_objects = ck
        .foreign_libs
        .iter()
        .filter(|p| !p.starts_with("system:"))
        .map(|p| {
            let p = dir.join(p);
            if p.is_relative() && !p.starts_with(".") { Path::new(".").join(p) } else { p }
        })
        .collect();
    // The libraries of the `foreign import`s whose procedures the program uses, and of those
    // marked `@(require)`.
    let mut used: Vec<usize> =
        ck.foreign_proc_import.values().chain(&ck.foreign_import_required).flat_map(|d| ck.foreign_import_libs.get(d).into_iter().flatten().copied()).collect();
    used.sort_unstable();
    used.dedup();
    let mut system_link_args = system_link_args(used.iter().map(|&i| ck.foreign_libs[i].as_str()));
    // `@(extra_linker_flags)` of the linked `foreign import`s, before the libraries
    // (M5.5 hardening, R-76).
    let mut decls: Vec<usize> = ck.foreign_proc_import.values().chain(&ck.foreign_import_required).copied().collect();
    decls.sort_unstable();
    decls.dedup();
    let flags: Vec<String> = decls.iter().flat_map(|d| ck.foreign_import_flags.get(d).into_iter().flatten().cloned()).collect();
    system_link_args.splice(0..0, flags);
    let file_deps = std::mem::take(&mut ck.file_deps);
    let warnings = ck
        .warnings
        .iter()
        .map(|(off, msg)| {
            let (f, l, c) = prog.source.locate(*off);
            format!("{f}({l}:{c}) Warning: {msg}")
        })
        .collect();
    Ok(Frontend { file: prog.source, module, foreign_objects, system_link_args, file_deps, warnings })
}
