//! `vili` command-line driver.
//!
//! Vili is an independent Odin compiler; it is not the official Odin compiler.
//!
//! ```text
//! vili check  FILE.odin | DIR     (DIR: one package, every .odin file in it; M3B)
//! vili interp FILE.odin            run through the OIR interpreter
//! vili build  FILE.odin [-o EXE] [--backend NAME] [--emit-oir PATH|-] [--timings PATH] [--keep-obj]
//! vili --version
//! vili --help
//! vili --backends                  list the code generators compiled into this binary
//! ```
//! `--backend` selects the code generator explicitly; a backend that is not compiled in is
//! an error, never a fallback. The default is `DEFAULT_BACKEND`: `native` (Cranelift only in a
//! build without the native backend).
//! Compile errors go to stderr as `path(line:col) Error: [category] message`, exit 1.

use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Instant;
use vili::{Timer, sys};

const USAGE: &str = "usage: vili (check|interp|build) (FILE.odin | DIR) [-o EXE] [--backend NAME] [--emit-oir PATH|-] [--timings PATH] [--keep-obj]";

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    eprintln!("run 'vili --help' for details");
    ExitCode::from(2)
}

fn help() {
    println!("Vili {}: an independent Odin compiler written in Rust (experimental, pre-alpha)", env!("CARGO_PKG_VERSION"));
    println!("Vili implements a limited subset of Odin and is not the official Odin compiler.\n");
    println!("{USAGE}\n");
    println!("commands:");
    println!("  check  FILE.odin    parse and type-check only");
    println!("  interp FILE.odin    run the program in the OIR interpreter");
    println!("  build  FILE.odin    compile and link an arm64 macOS executable (links with clang/ld)");
    println!("  (instead of FILE.odin, a directory: one package made of every .odin file in it)\n");
    println!("options:");
    println!("  -o EXE              output executable (default: FILE without its extension)");
    println!("  --backend NAME      code generator: {} (default: {DEFAULT_BACKEND})", BACKENDS.join(", "));
    println!("  --emit-oir PATH|-   write the verified OIR as text");
    println!("  --timings PATH      write per-phase timings as JSON");
    println!("  --keep-obj          keep the intermediate object file");
    println!("  --runtime           compile with the official base:runtime (M4, in progress)");
    println!("  --export-uses PATH  (check) write the name resolution as JSON, for comparison with");
    println!("                      the official -export-semantics (difftest semantics)");
    println!("  --backends          list the code generators compiled into this binary");
    println!("  --version           print the version");
    println!("  -h, --help          print this help");
}

struct Opts {
    cmd: String,
    input: PathBuf,
    output: Option<PathBuf>,
    emit_oir: Option<String>,
    timings: Option<PathBuf>,
    keep_obj: bool,
    backend: String,
    /// M4: load and compile the official `base:runtime` (runtime mode).
    runtime: bool,
    /// M4: `check --export-uses PATH`.
    export_uses: Option<PathBuf>,
}

fn parse_args() -> Option<Opts> {
    let mut args = std::env::args().skip(1);
    let cmd = args.next()?;
    if cmd == "--help" || cmd == "-h" {
        help();
        std::process::exit(0);
    }
    if cmd == "--version" {
        println!("vili {} (experimental, pre-alpha; Odin subset mode; backends: {})", env!("CARGO_PKG_VERSION"), BACKENDS.join(", "));
        std::process::exit(0);
    }
    if cmd == "--backends" {
        for b in BACKENDS {
            println!("{b}");
        }
        std::process::exit(0);
    }
    let mut o = Opts {
        cmd,
        input: PathBuf::new(),
        output: None,
        emit_oir: None,
        timings: None,
        keep_obj: false,
        backend: DEFAULT_BACKEND.into(),
        runtime: false,
        export_uses: None,
    };
    let mut input = None;
    while let Some(a) = args.next() {
        match a.as_str() {
            "-o" => o.output = Some(args.next()?.into()),
            "--emit-oir" => o.emit_oir = Some(args.next()?),
            "--timings" => o.timings = Some(args.next()?.into()),
            "--keep-obj" => o.keep_obj = true,
            "--runtime" => o.runtime = true,
            "--export-uses" => o.export_uses = Some(args.next()?.into()),
            "--backend" => o.backend = args.next()?,
            s if s.starts_with('-') => return None,
            s => input = Some(PathBuf::from(s)),
        }
    }
    o.input = input?;
    Some(o)
}

/// Code generators compiled into this binary.
const BACKENDS: &[&str] = &[
    #[cfg(feature = "cranelift")]
    "cranelift",
    #[cfg(feature = "native")]
    "native",
    #[cfg(feature = "native")]
    "native-baseline",
];
/// The default backend: the native backend (approved after the M3 review, 2026-12-14).
/// Cranelift is used by default only in a build that has no native backend.
const DEFAULT_BACKEND: &str = if cfg!(feature = "native") || !cfg!(feature = "cranelift") { "native" } else { "cranelift" };

fn main() -> ExitCode {
    let startup_ns = sys::ns_since_process_start();
    let startup_instr = sys::usage().instructions;
    let wall = Instant::now();
    // The recursive passes are bounded by the parser's nesting limits; this stack size
    // keeps those bounds safe even in unoptimized builds.
    std::thread::Builder::new()
        .stack_size(vili::FRONTEND_STACK)
        .spawn(move || driver(startup_ns, startup_instr, wall))
        .expect("spawn compiler thread")
        .join()
        .unwrap_or(ExitCode::from(101))
}

fn driver(startup_ns: u64, startup_instr: u64, wall: Instant) -> ExitCode {
    let Some(o) = parse_args() else { return usage() };
    if let Some(path) = &o.export_uses {
        if o.cmd != "check" {
            return usage();
        }
        let r = vili::export_uses(&o.input, &vili::loader::LoadOptions::new(o.runtime))
            .and_then(|json| std::fs::write(path, json).map_err(|e| format!("vili: cannot write {}: {e}", path.display())));
        return match r {
            Ok(()) => ExitCode::SUCCESS,
            Err(msg) => {
                eprintln!("{msg}");
                ExitCode::from(1)
            }
        };
    }
    let mut t = Timer::new();
    let fe = match vili::frontend_with(&o.input, &vili::loader::LoadOptions::new(o.runtime), &mut t) {
        Ok(fe) => fe,
        Err(msg) => {
            eprintln!("{msg}");
            return ExitCode::from(1);
        }
    };
    if let Some(dest) = &o.emit_oir {
        let text = oir::print::module_str(&fe.module);
        if dest == "-" {
            print!("{text}");
        } else if let Err(e) = std::fs::write(dest, text) {
            eprintln!("vili: cannot write {dest}: {e}");
            return ExitCode::from(1);
        }
    }
    match o.cmd.as_str() {
        "check" => ExitCode::SUCCESS,
        "interp" => interp(&fe.module),
        "build" => {
            let r = build(&o, &fe, &mut t);
            let total_ns = wall.elapsed().as_nanos() as u64 + startup_ns;
            if let (Some(path), Ok(link_rss)) = (&o.timings, &r) {
                let json = timings_json(&o.backend, &o.input, startup_ns, startup_instr, &t, total_ns, *link_rss);
                if let Err(e) = std::fs::write(path, json) {
                    eprintln!("vili: cannot write {}: {e}", path.display());
                    return ExitCode::from(1);
                }
            }
            match r {
                Ok(_) => ExitCode::SUCCESS,
                Err(msg) => {
                    eprintln!("{msg}");
                    ExitCode::from(1)
                }
            }
        }
        _ => usage(),
    }
}

fn interp(m: &oir::verify::Verified) -> ExitCode {
    // The interpreter recurses on the Rust stack once per OIR call (bounded by MAX_DEPTH).
    let outcome = std::thread::scope(|s| {
        std::thread::Builder::new()
            .stack_size(oir::interp::INTERP_STACK)
            .spawn_scoped(s, || {
                let mut it = oir::interp::Interpreter::new(m, vili::host::LibcHost);
                it.run_main(vili::lower::ENTRY)
            })
            .expect("spawn interpreter thread")
            .join()
            .expect("interpreter thread panicked")
    });
    match outcome {
        Ok(oir::interp::Outcome::Exit(code)) => sys::c_exit(code),
        // A compiled program dies with SIGTRAP and loses buffered output; do the same.
        // The trap's kind goes to stderr (the official runtime also reports there).
        Ok(oir::interp::Outcome::Trap(k)) => {
            eprintln!("vili: interpreter trap: {k:?}");
            sys::trap_now()
        }
        Err(e) => {
            sys::c_flush_stdout();
            eprintln!("vili: interpreter limitation: {e}");
            ExitCode::from(125)
        }
    }
}

fn codegen(backend: &str, m: &oir::verify::Verified) -> Result<Vec<u8>, String> {
    match backend {
        #[cfg(feature = "cranelift")]
        "cranelift" => codegen_cranelift::compile(m),
        #[cfg(feature = "native")]
        "native" => codegen_native::compile(m, codegen_native::Mode::Fast),
        #[cfg(feature = "native")]
        "native-baseline" => codegen_native::compile(m, codegen_native::Mode::Baseline),
        _ => {
            let _ = m;
            Err(format!(
                "vili: backend '{backend}' is not available in this build (available: {}); use 'check' or 'interp' to run without a backend",
                if BACKENDS.is_empty() { "none".to_string() } else { BACKENDS.join(", ") }
            ))
        }
    }
}

/// Returns the peak RSS of the linker process.
fn build(o: &Opts, fe: &vili::Frontend, t: &mut Timer) -> Result<u64, String> {
    let exe = o.output.clone().unwrap_or_else(|| o.input.with_extension(""));
    // `<exe>.o`, unless that would overwrite an object named by `foreign import` (e.g. building
    // `-o foo.x` next to `foo.o`): then `<exe>.vili.o`.
    let mut obj = exe.with_extension("o");
    let same = |a: &Path, b: &Path| a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(x), Ok(y)) if x == y);
    if fe.foreign_objects.iter().any(|f| same(f, &obj)) {
        obj = PathBuf::from(format!("{}.vili.o", exe.display()));
    }
    let bytes = codegen(&o.backend, &fe.module)?;
    t.lap("codegen");
    std::fs::write(&obj, bytes).map_err(|e| format!("vili: cannot write {}: {e}", obj.display()))?;
    t.lap("write_object");
    let mut cmd = Command::new("clang");
    cmd.arg("-arch").arg("arm64").arg(&obj);
    for f in &fe.foreign_objects {
        cmd.arg(f);
    }
    cmd.arg("-o").arg(&exe);
    let status = cmd.status().map_err(|e| format!("vili: cannot run clang: {e}"))?;
    t.lap("link");
    if !status.success() {
        return Err(format!("vili: linking failed ({status})"));
    }
    if !o.keep_obj {
        let _ = std::fs::remove_file(&obj);
    }
    Ok(sys::peak_rss(false))
}

fn timings_json(o_backend: &str, input: &Path, startup_ns: u64, startup_instr: u64, t: &Timer, total_ns: u64, link_rss: u64) -> String {
    let mut s = String::from("{\n");
    s += &format!("  \"input\": {:?},\n", input.display().to_string());
    s += &format!("  \"backend\": {:?},\n", o_backend);
    s += "  \"phases\": [\n";
    s += &format!("    {{\"name\": \"startup\", \"ns\": {startup_ns}, \"instructions\": {startup_instr}}}");
    for p in &t.phases {
        s += &format!(",\n    {{\"name\": {:?}, \"ns\": {}, \"instructions\": {}}}", p.name, p.ns, p.instructions);
    }
    s += "\n  ],\n";
    s += &format!("  \"total_ns\": {total_ns},\n");
    s += &format!("  \"peak_rss_bytes\": {},\n", sys::peak_rss(true));
    s += &format!("  \"link_peak_rss_bytes\": {link_rss}\n");
    s += "}\n";
    s
}
