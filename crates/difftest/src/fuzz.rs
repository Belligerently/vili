//! Robustness fuzzing of the frontend (lexer, parser, checker), the lowering and the OIR
//! verifier, in-process and on stable Rust (cargo-fuzz is not installed; decision recorded
//! in docs/M1-PROGRESS.md).
//!
//! Inputs are mutations of the test corpus and of generated programs: byte flips,
//! insertions and deletions, token-level deletion/duplication/swaps, splices between files
//! and insertion of keywords/operators. The oracle is simple and strict:
//! * no input may panic or crash any phase;
//! * every input the checker accepts must lower to OIR that passes the verifier, and every
//!   code generator linked into difftest (native in both register modes, and Cranelift
//!   when enabled) must compile that OIR without an error.
//!
//! Reproducers are written to work/difftest/fuzz/.

use crate::Env;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

pub(crate) struct Rng(pub(crate) u64);

impl Rng {
    pub(crate) fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    pub(crate) fn below(&mut self, n: usize) -> usize {
        if n == 0 { 0 } else { (self.next() % n as u64) as usize }
    }
}

const SNIPPETS: &[&str] = &[
    "(",
    ")",
    "{",
    "}",
    "[",
    "]",
    ";",
    "\n",
    ",",
    ":",
    "::",
    ":=",
    "=",
    "+=",
    "<<=",
    "%%",
    "&~",
    "..<",
    "..=",
    "?",
    "if ",
    " else ",
    "for ",
    "switch ",
    "case ",
    "case:",
    "break",
    "continue",
    "fallthrough",
    "return",
    "proc",
    "proc \"c\"",
    "->",
    "-> !",
    "cast(u8)",
    "#c_vararg",
    "..any",
    "foreign",
    "import",
    "package",
    "u8",
    "i64",
    "f32",
    "bool",
    "cstring",
    "true",
    "false",
    "0x",
    "1e",
    "1e400",
    "0.",
    "'a'",
    "'\\x",
    "\"",
    "\"\\u12",
    "/*",
    "*/",
    "//",
    "---",
    "_",
    "label:",
    "do",
    "when",
    "defer",
    "^",
    "&",
    "!",
    "~",
    "-",
    "<<",
    ">>",
    "9223372036854775808",
    "340282366920938463463374607431768211456",
];

pub(crate) fn mutate(rng: &mut Rng, src: &[u8], other: &[u8]) -> Vec<u8> {
    let mut v = src.to_vec();
    let rounds = 1 + rng.below(4);
    for _ in 0..rounds {
        let n = v.len();
        match rng.below(8) {
            0 if n > 0 => {
                let i = rng.below(n);
                v[i] ^= 1 << rng.below(8);
            }
            1 if n > 0 => {
                let i = rng.below(n);
                let len = 1 + rng.below(16.min(n - i));
                v.drain(i..i + len);
            }
            2 => {
                let i = rng.below(n + 1);
                let s = SNIPPETS[rng.below(SNIPPETS.len())];
                v.splice(i..i, s.bytes());
            }
            3 if n > 1 => {
                // duplicate a chunk
                let i = rng.below(n);
                let len = 1 + rng.below(64.min(n - i));
                let chunk: Vec<u8> = v[i..i + len].to_vec();
                let j = rng.below(v.len() + 1);
                v.splice(j..j, chunk);
            }
            4 if !other.is_empty() => {
                // splice a chunk of another file
                let i = rng.below(other.len());
                let len = 1 + rng.below(200.min(other.len() - i));
                let j = rng.below(n + 1);
                v.splice(j..j, other[i..i + len].iter().copied());
            }
            5 if n > 2 => {
                // swap two chunks of equal length
                let len = 1 + rng.below(8.min(n / 2));
                let i = rng.below(n - len);
                let j = rng.below(n - len);
                for k in 0..len {
                    v.swap(i + k, j + k);
                }
            }
            6 => {
                // deep nesting
                let i = rng.below(n + 1);
                let depth = 1 + rng.below(3000);
                let open = if rng.below(2) == 0 { "(" } else { "-" };
                let s = open.repeat(depth);
                v.splice(i..i, s.bytes());
            }
            _ if n > 0 => {
                let i = rng.below(n);
                v.truncate(i);
            }
            _ => {}
        }
    }
    v
}

/// Run every phase on `src`; Ok(true) if the checker accepted it, Err on an oracle violation.
pub(crate) fn check_one(src: &str) -> Result<bool, String> {
    let r = catch_unwind(AssertUnwindSafe(|| {
        let Ok(ast) = vili::parser::parse_file(src) else { return Ok(false) };
        let Ok(mut ck) = vili::check::check(&ast) else { return Ok(false) };
        // A checked program the lowering refuses is a checker/lowering mismatch.
        let m = vili::lower::lower(&ast, &mut ck).map_err(|d| format!("lowering refused a checked program: [{}] {}", d.cat.name(), d.msg))?;
        let _ = oir::print::module_str(&m);
        let v = oir::verify::verify(m).map_err(|errs| format!("OIR verification failed: {}", errs[0].msg))?;
        codegen_native::compile(&v, codegen_native::Mode::Fast).map_err(|e| format!("native backend: {e}"))?;
        codegen_native::compile(&v, codegen_native::Mode::Baseline).map_err(|e| format!("native-baseline backend: {e}"))?;
        #[cfg(feature = "cranelift")]
        codegen_cranelift::compile(&v).map_err(|e| format!("cranelift backend: {e}"))?;
        Ok(true)
    }));
    match r {
        Ok(r) => r,
        Err(p) => {
            Err(format!("panic: {}", p.downcast_ref::<String>().cloned().or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default()))
        }
    }
}

pub(crate) fn seed_inputs(env: &Env, seed: u64) -> Vec<Vec<u8>> {
    let mut seeds: Vec<Vec<u8>> = Vec::new();
    for dir in ["run", "reject", "unsupported", "abi"] {
        let mut files: Vec<PathBuf> = std::fs::read_dir(env.root.join("tests/odin").join(dir))
            .unwrap()
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| p.extension().is_some_and(|e| e == "odin"))
            .collect();
        files.sort();
        seeds.extend(files.iter().map(|f| std::fs::read(f).unwrap()));
    }
    for i in 0..20 {
        seeds.push(crate::progen::program(seed.wrapping_add(i), 15).into_bytes());
    }
    seeds
}

/// `difftest fuzz-dump N SEED DIR`: write N mutated inputs (deterministic, one stream) to
/// DIR, for comparing two compiler builds' diagnostics on the same inputs (M3A equivalence).
pub fn dump(env: &Env, n: usize, seed: u64, dir: &std::path::Path) -> bool {
    let seeds = seed_inputs(env, seed);
    std::fs::create_dir_all(dir).unwrap();
    let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 1);
    for i in 0..n {
        let a = &seeds[rng.below(seeds.len())];
        let b = &seeds[rng.below(seeds.len())];
        let bytes = mutate(&mut rng, a, b);
        // The compiler reads sources as UTF-8 text, as `run` does.
        let src = String::from_utf8_lossy(&bytes).into_owned();
        std::fs::write(dir.join(format!("fz_{seed}_{i:06}.odin")), src).unwrap();
    }
    println!("== fuzz-dump: {n} inputs written to {}", dir.display());
    true
}

pub fn run(env: &Env, n: usize, seed: u64) -> bool {
    let seeds = seed_inputs(env, seed);
    let out = env.work.join("fuzz");
    std::fs::create_dir_all(&out).unwrap();
    // Panics are expected to be caught; keep their messages off stderr.
    std::panic::set_hook(Box::new(|_| {}));
    let failures = Arc::new(Mutex::new(Vec::<String>::new()));
    let accepted = Arc::new(Mutex::new(0usize));
    let threads = 4;
    let handles: Vec<_> = (0..threads)
        .map(|t| {
            let seeds = seeds.clone();
            let failures = failures.clone();
            let accepted = accepted.clone();
            let out = out.clone();
            std::thread::Builder::new()
                .stack_size(vili::FRONTEND_STACK)
                .spawn(move || {
                    let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ (t as u64 + 1));
                    for i in (t..n).step_by(threads) {
                        let a = &seeds[rng.below(seeds.len())];
                        let b = &seeds[rng.below(seeds.len())];
                        let bytes = mutate(&mut rng, a, b);
                        let src = String::from_utf8_lossy(&bytes).into_owned();
                        match check_one(&src) {
                            Err(e) => {
                                let path = out.join(format!("crash_{seed}_{i}.odin"));
                                std::fs::write(&path, &src).unwrap();
                                failures.lock().unwrap().push(format!("{e} ({})", path.display()));
                            }
                            Ok(true) => *accepted.lock().unwrap() += 1,
                            Ok(false) => {}
                        }
                    }
                })
                .unwrap()
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    let _ = std::panic::take_hook();
    let f = failures.lock().unwrap();
    println!(
        "== fuzz ({n} mutated inputs from {} seeds; {} accepted by the checker, verified and compiled by every backend): {} failures",
        seeds.len(),
        accepted.lock().unwrap(),
        f.len()
    );
    for x in f.iter().take(30) {
        println!("FAIL {x}");
    }
    f.is_empty()
}
