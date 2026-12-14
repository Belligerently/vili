//! Differential testing against the pinned official Odin compiler.
//!
//! ```text
//! difftest corpus [FILTER]   run/, abi/, reject/ and unsupported/ under tests/odin
//! difftest gen N [SEED]      N generated programs (official vs each odinc backend vs interp)
//! difftest fuzz N [SEED]     lexer/parser/checker robustness fuzzing (in-process)
//! difftest abi N [SEED]      randomized C <-> Odin ABI matrix with embedded-literal oracle
//! difftest enc N [SEED]      native encoder vs llvm-mc and the clang assembler (bytes)
//! difftest oir N [SEED]      random OIR modules: interpreter vs every backend, minimized
//! difftest unwind            libunwind recovers callee-saved registers through each backend's frames
//! difftest bench KIND SIZE SEED BACKEND REPS [OBJ]   backend timing on identical verified OIR (JSON)
//! difftest bench-check KIND SIZE SEED                 a bench workload under every backend vs the interpreter
//! ```
//! Every odinc build is run once per backend compiled into odinc (`odinc --backends`), or
//! per backend listed in `DIFFTEST_BACKENDS=a,b`; each is named in every failure.
//! Expected results are never stored: every program is built with the official compiler
//! (`odin build FILE -file -o:none`) and its behaviour is the oracle. Official builds are
//! cached in work/difftest/ref keyed by a hash of the source text.

mod abigen;
mod bench;
mod encval;
mod fuzz;
mod oirgen;
mod progen;
mod unwind;

use std::collections::BTreeMap;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// Counts allocations for `difftest bench` (only while a measurement enables it).
#[global_allocator]
static ALLOC: bench::Counting = bench::Counting;

pub struct Env {
    pub root: PathBuf,
    pub odin: PathBuf,
    pub odinc: PathBuf,
    pub work: PathBuf,
    pub backends: Vec<String>,
}

impl Env {
    fn new() -> Env {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
        let odin =
            std::env::var_os("ODIN").map(PathBuf::from).unwrap_or_else(|| root.join("third_party/odin-release/odin-macos-arm64-nightly+2026-12-01/odin"));
        let odinc = std::env::current_exe().unwrap().parent().unwrap().join("odinc");
        let work = root.join("work/difftest");
        std::fs::create_dir_all(work.join("ref")).unwrap();
        std::fs::create_dir_all(work.join("out")).unwrap();
        let backends = match std::env::var("DIFFTEST_BACKENDS") {
            Ok(list) => list.split(',').map(str::to_string).filter(|s| !s.is_empty()).collect(),
            Err(_) => {
                let out = Command::new(&odinc).arg("--backends").output().expect("run odinc --backends");
                String::from_utf8_lossy(&out.stdout).lines().map(str::to_string).collect()
            }
        };
        Env { root, odin, odinc, work, backends }
    }
}

/// Observable behaviour of a program run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Behaviour {
    pub stdout: Vec<u8>,
    /// "exit N", "signal N" or "timeout".
    pub status: String,
}

pub fn run_exe(exe: &Path, args: &[&str]) -> Behaviour {
    let mut child =
        Command::new(exe).args(args).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap_or_else(|e| panic!("spawn {}: {e}", exe.display()));
    let mut out = child.stdout.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut v = Vec::new();
        std::io::Read::read_to_end(&mut out, &mut v).ok();
        v
    });
    let deadline = Instant::now() + Duration::from_secs(20);
    let status = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break match (s.code(), s.signal()) {
                (Some(c), _) => format!("exit {c}"),
                (_, Some(sig)) => format!("signal {sig}"),
                _ => "unknown".into(),
            };
        }
        if Instant::now() > deadline {
            child.kill().ok();
            child.wait().ok();
            break "timeout".into();
        }
        std::thread::sleep(Duration::from_millis(2));
    };
    Behaviour { stdout: reader.join().unwrap(), status }
}

pub fn fnv(bytes: &[u8]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x100_0000_01b3);
    }
    h
}

/// Build `src` with the official compiler (cached); returns the executable or the error text.
pub fn official_build(env: &Env, src: &Path, extra_key: &[u8]) -> Result<PathBuf, String> {
    let text = std::fs::read(src).unwrap();
    let key = fnv(&[text.as_slice(), extra_key, src.file_name().unwrap().as_encoded_bytes()].concat());
    let exe = env.work.join("ref").join(format!("{key:016x}"));
    if exe.exists() {
        return Ok(exe);
    }
    let tmp = env.work.join("ref").join(format!("{key:016x}.tmp{}", std::process::id()));
    let out = Command::new(&env.odin).arg("build").arg(src).arg("-file").arg("-o:none").arg(format!("-out:{}", tmp.display())).output().unwrap();
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr));
    }
    std::fs::rename(&tmp, &exe).unwrap();
    Ok(exe)
}

pub fn odinc(env: &Env, args: &[&str]) -> std::process::Output {
    Command::new(&env.odinc).args(args).output().unwrap()
}

/// First `path(line:col)` and `[category]` of a diagnostic text.
fn first_diag(text: &str) -> Option<(u32, u32, Option<String>)> {
    for line in text.lines() {
        let Some(open) = line.find(".odin(") else { continue };
        let rest = &line[open + 6..];
        let close = rest.find(')')?;
        let (l, c) = rest[..close].split_once(':')?;
        let cat = line.find('[').and_then(|i| line[i + 1..].find(']').map(|j| line[i + 1..i + 1 + j].to_string()));
        return Some((l.parse().ok()?, c.parse().ok()?, cat));
    }
    None
}

#[derive(Default)]
struct Tally {
    pass: usize,
    fail: Vec<String>,
}

pub fn show(b: &Behaviour) -> String {
    let s = String::from_utf8_lossy(&b.stdout);
    let s: String = s.chars().take(600).collect();
    format!("[{}] {s:?}", b.status)
}

/// Official vs every odinc backend vs the OIR interpreter. Returns an error description on mismatch.
pub fn compare_three(env: &Env, src: &Path, name: &str, prep: Option<&Path>) -> Result<(), String> {
    let key = prep.map(|p| std::fs::read(p).unwrap()).unwrap_or_default();
    let ref_exe = official_build(env, src, &key).map_err(|e| format!("official build failed: {e}"))?;
    let expect = run_exe(&ref_exe, &[]);
    let mut errs = Vec::new();
    for backend in &env.backends {
        let exe = env.work.join("out").join(format!("{name}.{backend}"));
        abigen::odinc_build(env, src, &exe, backend)?;
        let got = run_exe(&exe, &[]);
        if got != expect {
            errs.push(format!("{backend} differs\n  official: {}\n  {backend}: {}", show(&expect), show(&got)));
        }
    }
    if prep.is_none() {
        let interp = run_exe(&env.odinc, &["interp", src.to_str().unwrap()]);
        if interp != expect {
            errs.push(format!("interpreter differs\n  official: {}\n  interp:   {}", show(&expect), show(&interp)));
        }
    }
    if errs.is_empty() { Ok(()) } else { Err(errs.join("\n")) }
}

fn files(dir: &Path, ext: &str, filter: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).collect()).unwrap_or_default();
    v.retain(|p| p.extension().is_some_and(|e| e == ext) && p.to_string_lossy().contains(filter));
    v.sort();
    v
}

fn parallel<T: Sync, F: Fn(&T) -> Result<(), String> + Sync>(items: &[T], name: impl Fn(&T) -> String + Sync, f: F) -> Tally {
    let next = Mutex::new(0usize);
    let tally = Mutex::new(Tally::default());
    std::thread::scope(|s| {
        for _ in 0..4 {
            s.spawn(|| {
                loop {
                    let i = {
                        let mut n = next.lock().unwrap();
                        *n += 1;
                        *n - 1
                    };
                    let Some(it) = items.get(i) else { break };
                    let r = f(it);
                    let mut t = tally.lock().unwrap();
                    match r {
                        Ok(()) => t.pass += 1,
                        Err(e) => t.fail.push(format!("{}: {e}", name(it))),
                    }
                }
            });
        }
    });
    let mut t = tally.into_inner().unwrap();
    t.fail.sort();
    t
}

fn report(title: &str, t: &Tally, summary: &mut BTreeMap<String, (usize, usize)>) {
    println!("== {title}: {} passed, {} failed", t.pass, t.fail.len());
    for f in &t.fail {
        println!("FAIL {f}");
    }
    summary.insert(title.to_string(), (t.pass, t.fail.len()));
}

fn corpus(env: &Env, filter: &str) -> bool {
    let base = env.root.join("tests/odin");
    let mut summary = BTreeMap::new();

    let run = files(&base.join("run"), "odin", filter);
    let t = parallel(&run, |p| p.file_name().unwrap().to_string_lossy().into(), |p| compare_three(env, p, &p.file_stem().unwrap().to_string_lossy(), None));
    report("run (official vs each odinc backend vs interpreter)", &t, &mut summary);

    let abi = files(&base.join("abi"), "odin", filter);
    let t = parallel(
        &abi,
        |p| p.file_name().unwrap().to_string_lossy().into(),
        |p| {
            let c = p.with_extension("c");
            let o = p.with_extension("o");
            let st = Command::new("clang").args(["-c", "-O0", "-arch", "arm64"]).arg(&c).arg("-o").arg(&o).status().unwrap();
            if !st.success() {
                return Err("clang failed".into());
            }
            compare_three(env, p, &p.file_stem().unwrap().to_string_lossy(), Some(&c))
        },
    );
    report("abi (official vs each odinc backend, C objects)", &t, &mut summary);

    let reject = files(&base.join("reject"), "odin", filter);
    let t = parallel(
        &reject,
        |p| p.file_name().unwrap().to_string_lossy().into(),
        |p| {
            let text = std::fs::read_to_string(p).unwrap();
            let want_cat = text.lines().next().and_then(|l| l.strip_prefix("// expect-error: ")).ok_or("missing expect-error line")?.trim().to_string();
            let off = Command::new(&env.odin).arg("check").arg(p).arg("-file").output().unwrap();
            if off.status.success() {
                return Err("official compiler accepts the file".into());
            }
            let off_text = String::from_utf8_lossy(&off.stderr).to_string() + &String::from_utf8_lossy(&off.stdout);
            let (ol, oc, _) = first_diag(&off_text).ok_or_else(|| format!("cannot parse official diagnostic: {off_text}"))?;
            let ours = odinc(env, &["check", p.to_str().unwrap()]);
            if ours.status.success() {
                return Err("odinc accepts the file".into());
            }
            let our_text = String::from_utf8_lossy(&ours.stderr).to_string();
            let (l, c, cat) = first_diag(&our_text).ok_or_else(|| format!("cannot parse odinc diagnostic: {our_text}"))?;
            let cat = cat.unwrap_or_default();
            if (l, c) != (ol, oc) || cat != want_cat {
                return Err(format!("official {ol}:{oc} [{want_cat}] vs odinc {l}:{c} [{cat}]: {}", our_text.trim()));
            }
            Ok(())
        },
    );
    report("reject (position + category)", &t, &mut summary);

    let unsup = files(&base.join("unsupported"), "odin", filter);
    let t = parallel(
        &unsup,
        |p| p.file_name().unwrap().to_string_lossy().into(),
        |p| {
            official_build(env, p, b"").map_err(|e| format!("official compiler rejects it: {e}"))?;
            let ours = odinc(env, &["check", p.to_str().unwrap()]);
            let text = String::from_utf8_lossy(&ours.stderr).to_string();
            if ours.status.success() || !text.contains("[unsupported]") {
                return Err(format!("expected an [unsupported] error, got: {}", text.trim()));
            }
            Ok(())
        },
    );
    report("unsupported (refused, never miscompiled)", &t, &mut summary);

    let fails: usize = summary.values().map(|(_, f)| f).sum();
    let passes: usize = summary.values().map(|(p, _)| p).sum();
    println!("== TOTAL: {passes} passed, {fails} failed");
    fails == 0
}

fn main() {
    let env = Env::new();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let ok = match args.first().map(String::as_str) {
        Some("corpus") => corpus(&env, args.get(1).map_or("", String::as_str)),
        Some("gen") => {
            let n = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(50);
            let seed = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
            progen::run(&env, n, seed)
        }
        Some("unwind") => unwind::run(&env),
        Some("bench") => bench::run(&env, &args[1..]),
        Some("bench-check") => bench::check(&env, &args[1..]),
        Some("oir") => {
            let n = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(100);
            let seed = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
            oirgen::run(&env, n, seed)
        }
        Some("enc") => {
            let n = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(20_000);
            let seed = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
            encval::run(&env, n, seed)
        }
        Some("abi") => {
            let n = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(50);
            let seed = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
            abigen::run(&env, n, seed)
        }
        Some("fuzz") => {
            let n = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(20_000);
            let seed = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
            fuzz::run(&env, n, seed)
        }
        _ => {
            eprintln!(
                "usage: difftest (corpus [FILTER] | gen N [SEED] | fuzz N [SEED] | abi N [SEED] | enc N [SEED] | oir N [SEED] | unwind | bench KIND SIZE SEED BACKEND REPS [OBJ] | bench-check KIND SIZE SEED)"
            );
            std::process::exit(2);
        }
    };
    std::process::exit(if ok { 0 } else { 1 });
}
