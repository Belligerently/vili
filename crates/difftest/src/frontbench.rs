//! `difftest frontend FILE [REPS]`: in-process measurement of the frontend phases.
//!
//! For one source file it reports, per phase (lex, parse, check, lower, verify, drop):
//! * a cold first run with allocation counting: bytes and calls allocated, the peak and
//!   the net heap growth during the phase (`retained` is what the phase leaves alive,
//!   e.g. the AST after parsing);
//! * `REPS` warm repetitions without counting: wall time (median, min, CV) and
//!   instructions retired (median).
//!
//! `lex` tokenizes alone; `parse` includes its own tokenization (as `vili build` does).
//! `drop` frees the AST, the checker tables and the OIR module.
//! Output: one JSON object on stdout. Every run's raw values are included.

use crate::bench::{AllocStats, counting_start, counting_stop, median};
use std::time::Instant;
use vili::sys;

const PHASES: [&str; 6] = ["lex", "parse", "check", "lower", "verify", "drop"];

#[derive(Default, Clone, Copy)]
struct Sample {
    ns: u64,
    instr: u64,
}

struct Measure<'a> {
    counting: bool,
    out: &'a mut Vec<(Sample, AllocStats)>,
}

impl Measure<'_> {
    fn phase<T>(&mut self, f: impl FnOnce() -> T) -> T {
        if self.counting {
            counting_start();
        }
        let i0 = sys::usage().instructions;
        let t0 = Instant::now();
        let r = f();
        let ns = t0.elapsed().as_nanos() as u64;
        let instr = sys::usage().instructions.saturating_sub(i0);
        let a = if self.counting { counting_stop() } else { AllocStats::default() };
        self.out.push((Sample { ns, instr }, a));
        r
    }
}

struct Counts {
    tokens: usize,
    exprs: u32,
    decls: usize,
    oir_insts: usize,
    oir_funcs: usize,
}

/// One full frontend pass, timing each phase.
fn pass(src: &str, counting: bool) -> Result<(Vec<(Sample, AllocStats)>, Counts), String> {
    let mut out = Vec::with_capacity(PHASES.len());
    let mut m = Measure { counting, out: &mut out };
    let toks = m.phase(|| vili::lexer::tokenize(src)).map_err(|d| d.msg)?;
    let tokens = toks.len();
    drop(toks);
    let ast = m.phase(|| vili::parser::parse_file(src)).map_err(|d| d.msg)?;
    let mut ck = m.phase(|| vili::check::check(&ast)).map_err(|d| d.msg)?;
    let module = m.phase(|| vili::lower::lower(&ast, &mut ck)).map_err(|d| d.msg)?;
    let module = m.phase(|| oir::verify::verify(module)).map_err(|e| e[0].msg.clone())?;
    let counts =
        Counts { tokens, exprs: ast.expr_count() as u32, decls: ast.decls.len(), oir_insts: crate::bench::inst_count(&module), oir_funcs: module.funcs.len() };
    m.phase(move || {
        drop(module);
        drop(ck);
        drop(ast);
    });
    Ok((out, counts))
}

pub fn run(args: &[String]) -> bool {
    let Some(path) = args.first().cloned() else {
        eprintln!("usage: difftest frontend FILE [REPS]");
        return false;
    };
    let reps: usize = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(10).max(1);
    let h = std::thread::Builder::new().stack_size(vili::FRONTEND_STACK).spawn(move || measure(&path, reps)).expect("spawn frontend thread");
    match h.join() {
        Ok(Ok(json)) => {
            println!("{json}");
            true
        }
        Ok(Err(e)) => {
            eprintln!("frontend: {e}");
            false
        }
        Err(_) => {
            eprintln!("frontend: measurement thread panicked");
            false
        }
    }
}

fn measure(path: &str, reps: usize) -> Result<String, String> {
    let src = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
    let foot_before = sys::usage().phys_footprint_peak;
    let (cold, counts) = pass(&src, true)?;
    let foot_after_cold = sys::usage().phys_footprint_peak;
    let mut warm: Vec<Vec<Sample>> = vec![Vec::with_capacity(reps); PHASES.len()];
    for _ in 0..reps {
        let (r, _) = pass(&src, false)?;
        for (i, (s, _)) in r.into_iter().enumerate() {
            warm[i].push(s);
        }
    }
    let mut fields = Vec::new();
    for (i, name) in PHASES.iter().enumerate() {
        let (c, a) = cold[i];
        let ns: Vec<u64> = warm[i].iter().map(|s| s.ns).collect();
        let mut instr: Vec<u64> = warm[i].iter().map(|s| s.instr).collect();
        let mean = ns.iter().sum::<u64>() as f64 / ns.len() as f64;
        let sd = (ns.iter().map(|&x| (x as f64 - mean).powi(2)).sum::<f64>() / ns.len() as f64).sqrt();
        let raw = format!("{ns:?}");
        fields.push(format!(
            "\"{name}\":{{\"cold_ns\":{},\"cold_instructions\":{},\"alloc_bytes\":{},\"alloc_calls\":{},\"peak_live\":{},\"retained\":{},\
\"median_ns\":{},\"min_ns\":{},\"cv\":{:.4},\"instructions_median\":{},\"reps_ns\":{raw}}}",
            c.ns,
            c.instr,
            a.bytes,
            a.calls,
            a.peak,
            a.live,
            median(&mut ns.clone()),
            ns.iter().min().unwrap(),
            if mean > 0.0 { sd / mean } else { 0.0 },
            median(&mut instr),
        ));
    }
    // Frontend total = parse + check + lower + verify (lex is inside parse; drop excluded).
    let fe: Vec<u64> = (0..reps).map(|r| (1..5).map(|i| warm[i][r].ns).sum()).collect();
    let fe_instr: Vec<u64> = (0..reps).map(|r| (1..5).map(|i| warm[i][r].instr).sum()).collect();
    let fe_alloc: (u64, u64) = (1..5).fold((0, 0), |acc, i| (acc.0 + cold[i].1.bytes, acc.1 + cold[i].1.calls));
    Ok(format!(
        "{{\"file\":{:?},\"bytes\":{},\"lines\":{},\"tokens\":{},\"exprs\":{},\"decls\":{},\"oir_insts\":{},\"oir_funcs\":{},\"reps\":{reps},\
\"frontend_median_ns\":{},\"frontend_min_ns\":{},\"frontend_instructions_median\":{},\"frontend_alloc_bytes\":{},\"frontend_alloc_calls\":{},\
\"footprint_peak_before\":{foot_before},\"footprint_peak_after_cold\":{foot_after_cold},\"footprint_peak_end\":{},\"phases\":{{{}}}}}",
        path,
        src.len(),
        src.lines().count(),
        counts.tokens,
        counts.exprs,
        counts.decls,
        counts.oir_insts,
        counts.oir_funcs,
        median(&mut fe.clone()),
        fe.iter().min().unwrap(),
        median(&mut fe_instr.clone()),
        fe_alloc.0,
        fe_alloc.1,
        sys::usage().phys_footprint_peak,
        fields.join(","),
    ))
}
