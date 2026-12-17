//! Coverage-guided fuzzing on stable Rust (M5.5 investigation), with no tool to install.
//!
//! rustc's SanitizerCoverage pass is available on stable through `-Cpasses=sancov-module`.
//! With `trace-pc-guard` it calls the two callbacks below on every instrumented edge. They
//! keep one byte per edge and count the edges seen for the first time. `difftest covfuzz`
//! is the mutation loop of `difftest fuzz` (the same mutators and oracle), on one thread.
//! An input that reaches new edges joins the queue that later inputs are mutated from.
//! Without instrumentation the callbacks are never called, and the command says how to
//! build an instrumented `difftest`:
//!
//! ```text
//! RUSTFLAGS="-Cpasses=sancov-module -Cllvm-args=-sanitizer-coverage-level=3 \
//!   -Cllvm-args=-sanitizer-coverage-trace-pc-guard" \
//!   cargo build --release -p difftest --target-dir target/covfuzz
//! ```
//!
//! `--unguided` runs the same loop but never adds to the queue, so its coverage can be
//! compared with the guided run's.
//!
//! The callbacks are the instrumentation's C ABI: they take raw pointers to its guard
//! array, so this module allows `unsafe` (the workspace denies it elsewhere).
#![allow(unsafe_code)]

use crate::Env;
use crate::fuzz::{Rng, check_one, mutate, seed_inputs};
use std::sync::atomic::{AtomicU8, AtomicU32, AtomicUsize, Ordering};

const MAP: usize = 1 << 22;
static SEEN: [AtomicU8; MAP] = [const { AtomicU8::new(0) }; MAP];
static GUARDS: AtomicU32 = AtomicU32::new(0);
static COVERED: AtomicUsize = AtomicUsize::new(0);

/// Number the guards of one instrumented module (called before `main`).
///
/// # Safety
/// Called by the instrumentation with the bounds of a guard array.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __sanitizer_cov_trace_pc_guard_init(start: *mut u32, stop: *mut u32) {
    let mut g = start;
    while g < stop {
        // SAFETY: `start..stop` is the module's guard array.
        unsafe {
            if *g == 0 {
                *g = GUARDS.fetch_add(1, Ordering::Relaxed) % (MAP as u32 - 1) + 1;
            }
            g = g.add(1);
        }
    }
}

/// One instrumented edge was reached.
///
/// # Safety
/// Called by the instrumentation with a guard numbered by the function above.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn __sanitizer_cov_trace_pc_guard(g: *mut u32) {
    // SAFETY: a guard of a numbered module.
    let i = unsafe { *g } as usize;
    if SEEN[i].load(Ordering::Relaxed) == 0 {
        SEEN[i].store(1, Ordering::Relaxed);
        COVERED.fetch_add(1, Ordering::Relaxed);
    }
}

pub fn run(env: &Env, n: usize, seed: u64, guided: bool) -> bool {
    let guards = GUARDS.load(Ordering::Relaxed);
    if guards == 0 {
        println!("== covfuzz: this difftest is not instrumented; build it as crates/difftest/src/covfuzz.rs says");
        return false;
    }
    let out = env.work.join("covfuzz");
    std::fs::create_dir_all(&out).unwrap();
    let mut queue = seed_inputs(env, seed);
    let seeds = queue.len();
    std::panic::set_hook(Box::new(|_| {}));
    let mut rng = Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0x5eed);
    let mut failures = Vec::new();
    let (mut accepted, mut timeline) = (0usize, Vec::new());
    // The seeds' own coverage first.
    let f = |src: &[u8]| String::from_utf8_lossy(src).into_owned();
    let th = std::thread::Builder::new().stack_size(vili::FRONTEND_STACK);
    let result = th
        .spawn(move || {
            for s in &queue.clone() {
                let _ = check_one(&f(s));
            }
            let base = COVERED.load(Ordering::Relaxed);
            for i in 0..n {
                // Prefer recent finds: half the picks come from the newest quarter.
                let pick = |rng: &mut Rng, q: &Vec<Vec<u8>>| {
                    if rng.below(2) == 0 && q.len() > seeds { q.len() - 1 - rng.below((q.len() - seeds) / 4 + 1) } else { rng.below(q.len()) }
                };
                let a = pick(&mut rng, &queue);
                let b = rng.below(queue.len());
                let bytes = mutate(&mut rng, &queue[a], &queue[b]);
                let before = COVERED.load(Ordering::Relaxed);
                let src = f(&bytes);
                match check_one(&src) {
                    Err(e) => {
                        let path = out.join(format!("crash_{seed}_{i}.odin"));
                        std::fs::write(&path, &src).unwrap();
                        failures.push(format!("{e} ({})", path.display()));
                    }
                    Ok(true) => accepted += 1,
                    Ok(false) => {}
                }
                if guided && COVERED.load(Ordering::Relaxed) > before && queue.len() < 20_000 {
                    queue.push(bytes);
                }
                if (i + 1) % (n / 10).max(1) == 0 {
                    timeline.push((i + 1, COVERED.load(Ordering::Relaxed)));
                }
            }
            (base, queue.len(), accepted, timeline, failures)
        })
        .unwrap()
        .join();
    let _ = std::panic::take_hook();
    let (base, qlen, accepted, timeline, failures) = result.unwrap();
    let end = COVERED.load(Ordering::Relaxed);
    println!(
        "== covfuzz ({}; {n} inputs, seed {seed}): {guards} edges instrumented; seeds cover {base}, the run ends at {end} (+{}); queue {seeds} -> {qlen}; {accepted} accepted; {} failures",
        if guided { "guided" } else { "unguided" },
        end - base,
        failures.len()
    );
    println!("   coverage after N inputs: {}", timeline.iter().map(|(i, c)| format!("{i}:{c}")).collect::<Vec<_>>().join(" "));
    for x in failures.iter().take(30) {
        println!("FAIL {x}");
    }
    failures.is_empty()
}
