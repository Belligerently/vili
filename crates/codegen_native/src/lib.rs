//! Original native backend for Apple arm64 (milestone M2 feasibility experiment).
//!
//! Pipeline per function: verified OIR -> instruction selection + register assignment +
//! encoding in one forward pass (`func`) -> frame and branch fixups -> Mach-O object with
//! relocations and compact unwind (`macho`). No LLVM, Cranelift, regalloc2 or external
//! assembler is involved; the `object` crate only serializes the file format.
//!
//! The crate contains no `unsafe` code.

#![forbid(unsafe_code)]

pub mod enc;
mod func;
mod macho;

pub use func::Mode;

/// Compile a verified OIR module to the bytes of a Mach-O relocatable object.
pub fn compile(m: &oir::verify::Verified, mode: Mode) -> Result<Vec<u8>, String> {
    compile_with_stats(m, mode).map(|(obj, _)| obj)
}

/// Phase timings and sizes of one compilation (for benchmarks).
#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    /// Per-function code generation: analysis pre-pass, instruction selection, register
    /// assignment, encoding, frame and branch fixups. These run fused in one pass per
    /// function and cannot be timed separately without distorting them.
    pub codegen_ns: u64,
    /// Mach-O serialization: symbols, sections, relocations and compact unwind entries.
    pub object_ns: u64,
    /// Bytes of machine code (the `__text` section).
    pub text_bytes: u64,
}

/// [`compile`], also returning [`Stats`].
pub fn compile_with_stats(m: &oir::verify::Verified, mode: Mode) -> Result<(Vec<u8>, Stats), String> {
    let m: &oir::Module = m;
    let t0 = std::time::Instant::now();
    let code = m.funcs.iter().map(|f| func::compile(m, f, mode)).collect::<Result<Vec<_>, _>>()?;
    let t1 = std::time::Instant::now();
    let obj = macho::write(m, &code)?;
    let stats = Stats {
        codegen_ns: (t1 - t0).as_nanos() as u64,
        object_ns: t1.elapsed().as_nanos() as u64,
        text_bytes: code.iter().map(|c| c.words.len() as u64 * 4).sum(),
    };
    Ok((obj, stats))
}
