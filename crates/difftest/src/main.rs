//! Differential testing against the pinned official Odin compiler.
//!
//! ```text
//! difftest corpus [FILTER]   run/, abi/, reject/, unsupported/, runtime/, runtime_package/ and package/ under tests/odin
//! difftest gen N [SEED]      N generated programs (official vs each vili backend vs interp)
//! difftest fuzz N [SEED]     lexer/parser/checker robustness fuzzing (in-process)
//! difftest abi N [SEED]      randomized C <-> Odin ABI matrix with embedded-literal oracle
//! difftest sem N [SEED]      generated programs over the M3B features (pointers, slices, strings, groups, defer, ...)
//! difftest sem-emit K [SEED]  print one generated program of K snippets (M3B benchmark workloads)
//! difftest layout N [SEED]   random type declarations: size/align/offset probes and value round trips
//! difftest enc N [SEED]      native encoder vs llvm-mc and the clang assembler (bytes)
//! difftest oir N [SEED]      random OIR modules: interpreter vs every backend, minimized
//! difftest unwind            libunwind recovers callee-saved registers through each backend's frames
//! difftest bench KIND SIZE SEED BACKEND REPS [OBJ]   backend timing on identical verified OIR (JSON)
//! difftest bench-check KIND SIZE SEED                 a bench workload under every backend vs the interpreter
//! ```
//! Every vili build is run once per backend compiled into vili (`vili --backends`), or
//! per backend listed in `DIFFTEST_BACKENDS=a,b`; each is named in every failure.
//! Expected results are never stored: every program is built with the official compiler
//! (`odin build FILE -file -o:none`) and its behaviour is the oracle. Official builds are
//! cached in work/difftest/ref keyed by a hash of the source text.

mod abigen;
mod bench;
mod covfuzz;
mod encval;
mod frontbench;
mod fuzz;
mod layoutgen;
mod m7gen;
mod oirgen;
mod progen;
mod semgen;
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
    pub vili: PathBuf,
    pub work: PathBuf,
    pub backends: Vec<String>,
}

impl Env {
    fn new() -> Env {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
        let odin =
            std::env::var_os("ODIN").map(PathBuf::from).unwrap_or_else(|| root.join("third_party/odin-release/odin-macos-arm64-nightly+2026-12-01/odin"));
        let vili = std::env::current_exe().unwrap().parent().unwrap().join("vili");
        let work = root.join("work/difftest");
        std::fs::create_dir_all(work.join("ref")).unwrap();
        std::fs::create_dir_all(work.join("out")).unwrap();
        let backends = match std::env::var("DIFFTEST_BACKENDS") {
            Ok(list) => list.split(',').map(str::to_string).filter(|s| !s.is_empty()).collect(),
            Err(_) => {
                let out = Command::new(&vili).arg("--backends").output().expect("run vili --backends");
                String::from_utf8_lossy(&out.stdout).lines().map(str::to_string).collect()
            }
        };
        Env { root, odin, vili, work, backends }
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
    run_exe_full(exe, args).0
}

/// [`run_exe`] plus the standard error output.
pub fn run_exe_full(exe: &Path, args: &[&str]) -> (Behaviour, Vec<u8>) {
    let mut child =
        Command::new(exe).args(args).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap_or_else(|e| panic!("spawn {}: {e}", exe.display()));
    let mut out = child.stdout.take().unwrap();
    let mut err = child.stderr.take().unwrap();
    let reader = std::thread::spawn(move || {
        let mut v = Vec::new();
        std::io::Read::read_to_end(&mut out, &mut v).ok();
        v
    });
    let err_reader = std::thread::spawn(move || {
        let mut v = Vec::new();
        std::io::Read::read_to_end(&mut err, &mut v).ok();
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
    (Behaviour { stdout: reader.join().unwrap(), status }, err_reader.join().unwrap())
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

/// Build the package in directory `dir` with the official compiler (`odin build DIR`,
/// cached by the contents of its files); returns the executable or the error text.
pub fn official_build_dir(env: &Env, dir: &Path) -> Result<PathBuf, String> {
    // The key covers every file below `dir` (M5: imported subpackages too; it used to
    // cover the top-level files only, so an edit in `dir/a/` reused a stale build).
    fn walk(d: &Path, root: &Path, out: &mut Vec<u8>) {
        let mut entries: Vec<PathBuf> = std::fs::read_dir(d).map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).collect()).unwrap_or_default();
        entries.sort();
        for e in entries {
            if e.is_dir() {
                walk(&e, root, out);
            } else {
                out.extend(e.strip_prefix(root).unwrap_or(&e).as_os_str().as_encoded_bytes());
                out.extend(std::fs::read(&e).unwrap_or_default());
            }
        }
    }
    let mut key_bytes = dir.file_name().unwrap().as_encoded_bytes().to_vec();
    walk(dir, dir, &mut key_bytes);
    let key = fnv(&key_bytes) ^ 0x7061_636b; // "pack"
    let exe = env.work.join("ref").join(format!("{key:016x}"));
    if exe.exists() {
        return Ok(exe);
    }
    let tmp = env.work.join("ref").join(format!("{key:016x}.tmp{}", std::process::id()));
    let out = Command::new(&env.odin).arg("build").arg(dir).arg("-o:none").arg(format!("-out:{}", tmp.display())).output().unwrap();
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stdout).to_string() + &String::from_utf8_lossy(&out.stderr));
    }
    std::fs::rename(&tmp, &exe).unwrap();
    Ok(exe)
}

/// The file name and position of the first diagnostic in `text`.
fn first_diag_file(text: &str) -> Option<(String, u32, u32)> {
    // "Error:" or "Syntax Error:".
    let line = text.lines().find(|l| l.contains(") Error:") || l.contains(") Syntax Error:"))?;
    let open = line[..line.find(") ")?].rfind('(')?;
    let name = Path::new(&line[..open]).file_name()?.to_string_lossy().to_string();
    let (l, c) = first_diag(line).map(|(l, c, _)| (l, c))?;
    Some((name, l, c))
}

pub fn vili(env: &Env, args: &[&str]) -> std::process::Output {
    // Without `--runtime`, a corpus program is a subset-mode program (Vili's default became
    // runtime mode in M5.5).
    let subset: &[&str] = if args.contains(&"--runtime") { &[] } else { &["--subset"] };
    Command::new(&env.vili).args(args).args(subset).output().unwrap()
}

/// First `path(line:col)` and `[category]` of a diagnostic text. Warnings are skipped:
/// official's atomics analysis warns before its errors (M7.5, MR-26: the fuzzer had its own
/// copy of this function for that; the corpus's reject suite gives the same results either
/// way, checked when they were merged).
pub(crate) fn first_diag(text: &str) -> Option<(u32, u32, Option<String>)> {
    for line in text.lines() {
        let Some(open) = line.find(".odin(") else { continue };
        if line.contains(" Warning:") {
            continue;
        }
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

/// Official vs every vili backend vs the OIR interpreter. Returns an error description on mismatch.
pub fn compare_three(env: &Env, src: &Path, name: &str, prep: Option<&Path>) -> Result<(), String> {
    let key = prep.map(|p| std::fs::read(p).unwrap()).unwrap_or_default();
    let ref_exe = official_build(env, src, &key).map_err(|e| format!("official build failed: {e}"))?;
    let expect = run_exe(&ref_exe, &[]);
    let mut errs = Vec::new();
    for backend in &env.backends {
        let exe = env.work.join("out").join(format!("{name}.{backend}"));
        abigen::vili_build(env, src, &exe, backend)?;
        let got = run_exe(&exe, &[]);
        if got != expect {
            errs.push(format!("{backend} differs\n  official: {}\n  {backend}: {}", show(&expect), show(&got)));
        }
    }
    if prep.is_none() {
        let interp = run_exe(&env.vili, &["interp", src.to_str().unwrap(), "--subset"]);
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
    report("run (official vs each vili backend vs interpreter)", &t, &mut summary);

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
    report("abi (official vs each vili backend, C objects)", &t, &mut summary);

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
            // M7: `// vili-mode: runtime` (in the first lines) checks the file with
            // `base:runtime` (Vili's `--runtime`), for errors in calls to runtime procedures.
            let runtime = text.lines().take(3).any(|l| l.trim() == "// vili-mode: runtime");
            let mut args = vec!["check", p.to_str().unwrap()];
            if runtime {
                args.push("--runtime");
            }
            let ours = vili(env, &args);
            if ours.status.success() {
                return Err("vili accepts the file".into());
            }
            let our_text = String::from_utf8_lossy(&ours.stderr).to_string();
            let (l, c, cat) = first_diag(&our_text).ok_or_else(|| format!("cannot parse vili diagnostic: {our_text}"))?;
            let cat = cat.unwrap_or_default();
            if (l, c) != (ol, oc) || cat != want_cat {
                return Err(format!("official {ol}:{oc} [{want_cat}] vs vili {l}:{c} [{cat}]: {}", our_text.trim()));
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
            let ours = vili(env, &["check", p.to_str().unwrap()]);
            let text = String::from_utf8_lossy(&ours.stderr).to_string();
            if ours.status.success() || !text.contains("[unsupported]") {
                return Err(format!("expected an [unsupported] error, got: {}", text.trim()));
            }
            Ok(())
        },
    );
    report("unsupported (refused, never miscompiled)", &t, &mut summary);

    // M4: programs using the official `base:runtime` (vili `--runtime`). Standard output,
    // standard error and exit status must match; the interpreter is not used, since it
    // cannot call the foreign procedures the runtime writes output with.
    let rt = files(&base.join("runtime"), "odin", filter);
    let t = parallel(
        &rt,
        |p| p.file_name().unwrap().to_string_lossy().into(),
        |p| {
            let name = p.file_stem().unwrap().to_string_lossy().to_string();
            let ref_exe = official_build(env, p, b"runtime").map_err(|e| format!("official build failed: {e}"))?;
            let expect = run_exe_full(&ref_exe, &[]);
            let mut errs = Vec::new();
            // M7: `// vili-backends: native` (in the first lines) limits a test to the
            // backends named; every other backend must then refuse the program with a
            // "not supported by the ... backend" error (as Cranelift refuses `intrinsics.alloca`).
            let text = std::fs::read_to_string(p).unwrap_or_default();
            let only: Option<Vec<&str>> =
                text.lines().take(3).find_map(|l| l.strip_prefix("// vili-backends: ")).map(|l| l.split(',').map(str::trim).collect());
            for backend in &env.backends {
                let exe = env.work.join("out").join(format!("rt_{name}.{backend}"));
                let b = vili(env, &["build", p.to_str().unwrap(), "--runtime", "-o", exe.to_str().unwrap(), "--backend", backend]);
                if only.as_ref().is_some_and(|o| !o.contains(&backend.as_str())) {
                    let msg = String::from_utf8_lossy(&b.stderr);
                    if b.status.success() || !msg.contains("not supported by the") {
                        errs.push(format!("{backend} should refuse this test (vili-backends), got: {}", msg.trim()));
                    }
                    continue;
                }
                if !b.status.success() {
                    errs.push(format!("vili build ({backend}) failed: {}", String::from_utf8_lossy(&b.stderr).trim()));
                    continue;
                }
                let got = run_exe_full(&exe, &[]);
                if got != expect {
                    errs.push(format!(
                        "{backend} differs\n  official: {} stderr {:?}\n  {backend}: {} stderr {:?}",
                        show(&expect.0),
                        String::from_utf8_lossy(&expect.1),
                        show(&got.0),
                        String::from_utf8_lossy(&got.1)
                    ));
                }
            }
            if errs.is_empty() { Ok(()) } else { Err(errs.join("\n")) }
        },
    );
    report("runtime (official vs each vili backend with base:runtime: stdout, stderr, status)", &t, &mut summary);

    // M5: multi-package programs with the official `base:runtime` (directories under
    // tests/odin/runtime_package), compared like the runtime suite.
    let rp: Vec<PathBuf> = std::fs::read_dir(base.join("runtime_package"))
        .map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_dir()).collect())
        .unwrap_or_default();
    let mut rp: Vec<PathBuf> = rp.into_iter().filter(|p| p.to_string_lossy().contains(filter)).collect();
    rp.sort();
    let t = parallel(
        &rp,
        |p| p.file_name().unwrap().to_string_lossy().into(),
        |p| {
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            let ref_exe = official_build_dir(env, p).map_err(|e| format!("official build failed: {e}"))?;
            let expect = run_exe_full(&ref_exe, &[]);
            let mut errs = Vec::new();
            for backend in &env.backends {
                let exe = env.work.join("out").join(format!("rtp_{name}.{backend}"));
                let b = vili(env, &["build", p.to_str().unwrap(), "--runtime", "-o", exe.to_str().unwrap(), "--backend", backend]);
                if !b.status.success() {
                    errs.push(format!("vili build ({backend}) failed: {}", String::from_utf8_lossy(&b.stderr).trim()));
                    continue;
                }
                let got = run_exe_full(&exe, &[]);
                if got != expect {
                    errs.push(format!(
                        "{backend} differs\n  official: {} stderr {:?}\n  {backend}: {} stderr {:?}",
                        show(&expect.0),
                        String::from_utf8_lossy(&expect.1),
                        show(&got.0),
                        String::from_utf8_lossy(&got.1)
                    ));
                }
            }
            if errs.is_empty() { Ok(()) } else { Err(errs.join("\n")) }
        },
    );
    report("runtime_package (multi-package programs with base:runtime: stdout, stderr, status)", &t, &mut summary);

    // Packages (M3B minimal multi-file support): each directory is one package.
    let mut pkgs: Vec<PathBuf> =
        std::fs::read_dir(base.join("package")).map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_dir()).collect()).unwrap_or_default();
    pkgs.retain(|p| p.to_string_lossy().contains(filter));
    pkgs.sort();
    let t = parallel(
        &pkgs,
        |p| p.file_name().unwrap().to_string_lossy().into(),
        |p| {
            let name = p.file_name().unwrap().to_string_lossy().to_string();
            if name.starts_with("reject_") {
                let expect = std::fs::read_to_string(p.join("EXPECT")).map_err(|_| "missing EXPECT file")?;
                let want_cat = expect.trim().to_string();
                let off = Command::new(&env.odin).arg("check").arg(p).output().unwrap();
                if off.status.success() {
                    return Err("official compiler accepts the package".into());
                }
                let off_text = String::from_utf8_lossy(&off.stderr).to_string() + &String::from_utf8_lossy(&off.stdout);
                let want = first_diag_file(&off_text).ok_or_else(|| format!("cannot parse official diagnostic: {off_text}"))?;
                let ours = vili(env, &["check", p.to_str().unwrap()]);
                if ours.status.success() {
                    return Err("vili accepts the package".into());
                }
                let our_text = String::from_utf8_lossy(&ours.stderr).to_string();
                let got = first_diag_file(&our_text).ok_or_else(|| format!("cannot parse vili diagnostic: {our_text}"))?;
                let cat = first_diag(&our_text).and_then(|d| d.2).unwrap_or_default();
                if got != want || cat != want_cat {
                    return Err(format!("official {want:?} [{want_cat}] vs vili {got:?} [{cat}]: {}", our_text.trim()));
                }
                return Ok(());
            }
            let ref_exe = official_build_dir(env, p).map_err(|e| format!("official build failed: {e}"))?;
            let expect = run_exe(&ref_exe, &[]);
            let mut errs = Vec::new();
            for backend in &env.backends {
                let exe = env.work.join("out").join(format!("pkg_{name}.{backend}"));
                abigen::vili_build(env, p, &exe, backend)?;
                let got = run_exe(&exe, &[]);
                if got != expect {
                    errs.push(format!("{backend} differs\n  official: {}\n  {backend}: {}", show(&expect), show(&got)));
                }
            }
            let interp = run_exe(&env.vili, &["interp", p.to_str().unwrap(), "--subset"]);
            if interp != expect {
                errs.push(format!("interpreter differs\n  official: {}\n  interp:   {}", show(&expect), show(&interp)));
            }
            if errs.is_empty() { Ok(()) } else { Err(errs.join("\n")) }
        },
    );
    report("package (directories: official vs each vili backend vs interpreter; reject_*: file + position + category)", &t, &mut summary);

    let fails: usize = summary.values().map(|(_, f)| f).sum();
    let passes: usize = summary.values().map(|(p, _)| p).sum();
    println!("== TOTAL: {passes} passed, {fails} failed");
    fails == 0
}

/// `difftest parse-files FILE...`: parse every file with Vili's parser (no checking) and
/// print `ok` or the first diagnostic with its line and column.
/// `load-program PATH [--runtime]`: load a program and list its packages and files.
fn load_program(args: &[String]) -> bool {
    let runtime = args.iter().any(|a| a == "--runtime");
    let Some(path) = args.iter().find(|a| !a.starts_with("--")) else {
        println!("usage: difftest load-program PATH [--runtime]");
        return false;
    };
    match vili::loader::load(std::path::Path::new(path), &vili::loader::LoadOptions::new(runtime)) {
        Ok(p) => {
            for (i, pk) in p.packages.iter().enumerate() {
                let decl = &p.ast.packages[i];
                println!("package {i} {} ({:?}) {}", p.ast.name(&decl.name), pk.kind, pk.dir.display());
                for &f in &decl.files {
                    let (path, _, _) = p.source.locate(p.ast.file_starts[f as usize]);
                    println!("  {}", path);
                }
            }
            println!("== {} packages, {} files, {} declarations, {} bytes", p.packages.len(), p.ast.file_starts.len(), p.ast.decls.len(), p.source.text.len());
            true
        }
        Err(e) => {
            println!("{e}");
            false
        }
    }
}

fn parse_files(files: &[String]) -> bool {
    let mut fails = 0;
    for f in files {
        let text = match std::fs::read_to_string(f) {
            Ok(t) => t,
            Err(e) => {
                println!("{f}: cannot read: {e}");
                fails += 1;
                continue;
            }
        };
        match vili::parser::parse_file(&text) {
            Ok(_) => println!("ok   {f}"),
            Err(d) => {
                let pre = &text[..(d.span.lo as usize).min(text.len())];
                let line = pre.matches('\n').count() + 1;
                let col = pre.len() - pre.rfind('\n').map_or(0, |i| i + 1) + 1;
                println!("FAIL {f}({line}:{col}) [{:?}] {}", d.cat, d.msg);
                fails += 1;
            }
        }
    }
    println!("== parse-files: {} ok, {fails} failed", files.len() - fails);
    fails == 0
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    // In-process frontend measurement needs neither the vili binary nor the official compiler.
    if args.first().map(String::as_str) == Some("frontend") {
        std::process::exit(if frontbench::run(&args[1..]) { 0 } else { 1 });
    }
    // Parser coverage (M4): parse each file on its own and report the first error, if any.
    if args.first().map(String::as_str) == Some("parse-files") {
        std::process::exit(if parse_files(&args[1..]) { 0 } else { 1 });
    }
    if args.first().map(String::as_str) == Some("load-program") {
        std::process::exit(if load_program(&args[1..]) { 0 } else { 1 });
    }
    let env = Env::new();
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
        Some("oirmem") => {
            let n = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(100);
            let seed = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
            oirgen::run_mem(&env, n, seed)
        }
        Some("enc") => {
            let n = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(20_000);
            let seed = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
            encval::run(&env, n, seed)
        }
        Some("sem-emit") => {
            let n = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(50);
            let seed = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
            print!("{}", semgen::sized(seed, Some(n)));
            true
        }
        Some("sem") => {
            let n = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(50);
            let seed = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
            semgen::run(&env, n, seed)
        }
        Some("layout") => {
            let n = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(50);
            let seed = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
            layoutgen::run(&env, n, seed)
        }
        Some("abi") => {
            let n = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(50);
            let seed = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
            abigen::run(&env, n, seed)
        }
        Some("fuzz-dump") => {
            let n = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(5_000);
            let seed = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
            let dir = args.get(3).map_or_else(|| env.work.join("fuzz-dump"), PathBuf::from);
            fuzz::dump(&env, n, seed, &dir)
        }
        Some("fuzz") => {
            let n = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(20_000);
            let seed = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
            fuzz::run(&env, n, seed)
        }
        Some("m7fuzz") => {
            let n = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(100);
            let seed = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
            m7gen::run(&env, n, seed, args.iter().any(|a| a == "--invalid"))
        }
        Some("covfuzz") => {
            let n = args.get(1).and_then(|s| s.parse().ok()).unwrap_or(20_000);
            let seed = args.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
            covfuzz::run(&env, n, seed, !args.iter().any(|a| a == "--unguided"))
        }
        _ => {
            eprintln!(
                "usage: difftest (corpus [FILTER] | gen N [SEED] | fuzz N [SEED] | m7fuzz N [SEED] [--invalid] | covfuzz N [SEED] [--unguided] | fuzz-dump N [SEED] [DIR] | abi N [SEED] | enc N [SEED] | oir N [SEED] | unwind | bench KIND SIZE SEED BACKEND REPS [OBJ] | bench-check KIND SIZE SEED | frontend FILE [REPS])"
            );
            std::process::exit(2);
        }
    };
    std::process::exit(if ok { 0 } else { 1 });
}
