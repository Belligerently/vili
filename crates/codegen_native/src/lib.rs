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

pub use func::{Mode, ParamLoc, param_locations};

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
    /// Values the register allocator evicted to stack slots (Fast mode).
    pub evictions: u64,
}

/// [`compile`], also returning [`Stats`].
///
/// Functions are compiled one at a time into reused buffers and appended to the object
/// immediately (M3A). `codegen_ns` and `object_ns` are the summed per-function code
/// generation and object-writing times.
pub fn compile_with_stats(m: &oir::verify::Verified, mode: Mode) -> Result<(Vec<u8>, Stats), String> {
    let m: &oir::Module = m;
    let mut scratch = func::Scratch::default();
    // Testing hook (M6): compile every function with the far-branch layout that branch
    // relaxation otherwise uses only for functions whose conditional branches are out of
    // range, so the whole corpus can exercise it.
    scratch.force_far = std::env::var_os("VILI_NATIVE_FAR_BRANCHES").is_some_and(|v| v == "1");
    scratch.force_share = std::env::var_os("VILI_NATIVE_SHARE_HOMES").is_some_and(|v| v == "1");
    // M6: Fast mode first runs the block-local OIR cleanup (`oir::opt`) on a copy of each
    // function; Baseline compiles the OIR as given (the unoptimized reference).
    let mut osc = oir::opt::OptScratch::default();
    let mut work = oir::Func {
        name: String::new(),
        sig: oir::Sig::default(),
        linkage: oir::Linkage::Local,
        locals: Vec::new(),
        value_types: Vec::new(),
        blocks: Vec::new(),
        insts: Vec::new(),
        operands: Vec::new(),
        slots: Vec::new(),
    };
    let verify_opt = cfg!(debug_assertions) || std::env::var_os("VILI_VERIFY_OPT").is_some_and(|v| v == "1");
    let mut w = macho::Writer::new(m);
    let (mut codegen_ns, mut object_ns, mut text_bytes, mut evictions) = (0u64, 0u64, 0u64, 0u64);
    for f in &m.funcs {
        let t0 = std::time::Instant::now();
        let c = if mode == Mode::Fast {
            oir::opt::copy_func(&mut work, f);
            oir::opt::optimize(m, &mut work, &mut osc);
            // M7.5 (INVARIANTS §9 item 1): the optimized function is verified before it is
            // compiled in debug builds, and in release builds with VILI_VERIFY_OPT=1.
            if verify_opt && let Err(errs) = oir::verify::verify_func_of(m, &work) {
                let list: Vec<String> = errs.iter().map(|e| e.to_string()).collect();
                return Err(format!("internal error: oir::opt produced invalid OIR for @{}:\n{}", f.name, list.join("\n")));
            }
            func::compile(m, &work, mode, &mut scratch)?
        } else {
            func::compile(m, f, mode, &mut scratch)?
        };
        let t1 = std::time::Instant::now();
        w.add_func(&c);
        text_bytes += c.words.len() as u64 * 4;
        evictions += c.evictions as u64;
        scratch.recycle(c);
        object_ns += t1.elapsed().as_nanos() as u64;
        codegen_ns += (t1 - t0).as_nanos() as u64;
    }
    let t2 = std::time::Instant::now();
    let obj = w.finish()?;
    object_ns += t2.elapsed().as_nanos() as u64;
    Ok((obj, Stats { codegen_ns, object_ns, text_bytes, evictions }))
}
