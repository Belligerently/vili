//! `vili` command-line driver.
//!
//! Vili is an independent Odin compiler; it is not the official Odin compiler.
//!
//! ```text
//! vili check  FILE.odin | DIR     (DIR: one package, every .odin file in it; M3B)
//! vili interp FILE.odin            run through the OIR interpreter
//! vili build  FILE.odin [-o EXE] [--backend NAME] [--emit-oir PATH|-] [--timings PATH|-] [--keep-obj]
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

const USAGE: &str = "usage: vili (build|run|check|test|interp) (FILE.odin | DIR) [options]";

fn usage() -> ExitCode {
    eprintln!("{USAGE}");
    eprintln!("run 'vili --help' for details");
    ExitCode::from(2)
}

fn help() {
    println!("Vili {}: an independent compiler for the Odin programming language, written in Rust", env!("CARGO_PKG_VERSION"));
    println!("Alpha software for arm64 macOS. Vili is not the official Odin compiler and supports a");
    println!("subset of the language; see the documentation for what is supported.\n");
    println!("{USAGE}\n");
    println!("commands:");
    println!("  build  PATH         compile and link an executable (links with clang from the Xcode");
    println!("                      Command Line Tools)");
    println!("  run    PATH         build, then run the executable (arguments after '--' are passed on)");
    println!("  check  PATH         parse and type-check only");
    println!("  test   PATH         build the package's @(test) procedures with a simple sequential");
    println!("                      runner and run them");
    println!("  interp PATH         run the program in the OIR interpreter (a testing aid)");
    println!("  PATH is a package directory (every .odin file in it) or a single .odin file.\n");
    println!("options (Odin spellings):");
    println!("  -out:EXE            output executable (also: -o EXE); default: the file or directory name");
    println!("  -define:NAME=VALUE  set the value of #config(NAME, default)");
    println!("  -collection:NAME=PATH  add an import collection (NAME:path imports)");
    println!("  -file               accepted for compatibility (a .odin path is always one file)");
    println!("  -no-entry-point     (check) a package without 'main' is not an error");
    println!("  -disable-assert     ODIN_DISABLE_ASSERT is true: assert() is not called");
    println!("  -no-bounds-check    ODIN_NO_BOUNDS_CHECK is true: no index or slice is checked");
    println!("  -dynamic-literals   allow dynamic array and map literals in every file (else '#+feature dynamic-literals')");
    println!("  -o:MODE             accepted for compatibility; there is one code quality level (warns unless none/minimal)");
    println!("  -debug              accepted with a warning; Vili does not generate debug information");
    println!("  -build-mode:exe     the only build mode; -target:darwin_arm64 is the only target");
    println!("  -extra-linker-flags:\"FLAGS\"  pass FLAGS to the linker (clang)");
    println!("  -microarch:X, -use-separate-modules, -thread-count:N, -vet*,");
    println!("  -strict-style, -ignore-unused-defineables: accepted; they do not change what Vili");
    println!("                      does (some warn)\n");
    println!("Vili options:");
    println!("  --check-all         (check) check every declaration of every imported package, not only");
    println!("                      those the program reaches");
    println!("  --backend NAME      code generator: {} (default: {DEFAULT_BACKEND})", BACKENDS.join(", "));
    println!("  --subset            compile without base:runtime (the restricted M1 subset mode)");
    println!("  --emit-oir PATH|-   write the verified OIR as text");
    println!("  --emit-oir-opt PATH|-  write the OIR as the native backend compiles it (after its local cleanup)");
    println!("  --timings PATH|-    write per-phase timings as JSON");
    println!("  --keep-obj          keep the intermediate object file");
    println!("  --export-uses PATH  (check) write the name resolution as JSON");
    println!("  --backends          list the code generators compiled into this binary");
    println!("  --version, version  print the version");
    println!("  -h, --help, help    print this help\n");
    println!("environment:");
    println!("  ODIN_ROOT           the Odin libraries (base, core, ...) to compile against; default:");
    println!("                      lib/vili/odin beside the installation's bin directory");
}

fn version_line() -> String {
    format!(
        "vili {} ({}; arm64 macOS; backends: {}; Odin language and libraries: dev-2026-12)",
        env!("CARGO_PKG_VERSION"),
        option_env!("VILI_GIT_REV").unwrap_or("unknown revision"),
        BACKENDS.join(", ")
    )
}

struct Opts {
    cmd: String,
    input: PathBuf,
    output: Option<PathBuf>,
    emit_oir: Option<String>,
    emit_oir_opt: Option<String>,
    timings: Option<PathBuf>,
    keep_obj: bool,
    backend: String,
    /// Load and compile the official `base:runtime` (the default since M5.5; `--subset`
    /// turns it off).
    runtime: bool,
    /// `check --export-uses PATH`.
    export_uses: Option<PathBuf>,
    /// M5.5: `-define:`, `-collection:`, `--check-all`, `-no-entry-point`.
    defines: Vec<(String, String)>,
    collections: Vec<(String, PathBuf)>,
    check_all: bool,
    no_entry_point: bool,
    /// `-disable-assert`: `ODIN_DISABLE_ASSERT` is true.
    disable_assert: bool,
    /// `-no-bounds-check` (M6.5).
    no_bounds_check: bool,
    /// `-dynamic-literals` (M7).
    dynamic_literals: bool,
    /// `run`: the program's arguments (after `--`).
    program_args: Vec<String>,
    /// `-extra-linker-flags:"..."`, split at white space (passed to clang).
    linker_flags: Vec<String>,
    /// `-export-dependencies:make|json` and `-export-dependencies-file:PATH` (M7).
    export_deps: Option<(bool, Option<PathBuf>)>,
}

impl Opts {
    fn load_options(&self) -> vili::loader::LoadOptions {
        let mut l = vili::loader::LoadOptions::new(self.runtime);
        l.test = self.cmd == "test";
        l.defines = self.defines.clone();
        l.collections = self.collections.clone();
        l.check_all = self.check_all;
        l.no_entry_point = self.no_entry_point;
        l.disable_assert = self.disable_assert;
        l.no_bounds_check = self.no_bounds_check;
        l.dynamic_literals = self.dynamic_literals;
        l
    }
}

/// Parses the command line; `Err` is a message for the user (exit status 2).
fn parse_args() -> Result<Opts, String> {
    let mut args = std::env::args().skip(1);
    let Some(cmd) = args.next() else { return Err(String::new()) };
    match cmd.as_str() {
        "--help" | "-h" | "help" => {
            help();
            std::process::exit(0);
        }
        "--version" | "version" => {
            println!("{}", version_line());
            std::process::exit(0);
        }
        "--backends" => {
            for b in BACKENDS {
                println!("{b}");
            }
            std::process::exit(0);
        }
        "build" | "run" | "check" | "test" | "interp" => {}
        _ => return Err(format!("vili: unknown command '{cmd}'")),
    }
    let mut o = Opts {
        cmd,
        input: PathBuf::new(),
        output: None,
        emit_oir: None,
        emit_oir_opt: None,
        timings: None,
        keep_obj: false,
        backend: DEFAULT_BACKEND.into(),
        runtime: true,
        export_uses: None,
        defines: Vec::new(),
        collections: Vec::new(),
        check_all: false,
        no_entry_point: false,
        disable_assert: false,
        no_bounds_check: false,
        dynamic_literals: false,
        program_args: Vec::new(),
        linker_flags: Vec::new(),
        export_deps: None,
    };
    let mut input = None;
    let missing = |f: &str| format!("vili: {f} expects a value");
    while let Some(a) = args.next() {
        let (flag, value) = match a.split_once(':') {
            Some((f, v)) if f.starts_with('-') && !f.starts_with("--") => (f.to_string(), Some(v.to_string())),
            _ => (a.clone(), None),
        };
        match (flag.as_str(), value) {
            ("--", None) if o.cmd == "run" => {
                o.program_args = args.by_ref().collect();
            }
            ("-o", None) => o.output = Some(args.next().ok_or_else(|| missing("-o"))?.into()),
            ("-out", Some(v)) => o.output = Some(v.into()),
            ("-o", Some(mode)) => match mode.as_str() {
                "none" | "minimal" => {}
                "size" | "speed" | "aggressive" => eprintln!("vili: warning: -o:{mode} has no effect; Vili has no optimizing mode"),
                _ => return Err(format!("vili: unknown optimization mode '-o:{mode}'")),
            },
            ("-define", Some(v)) => {
                let Some((name, value)) = v.split_once('=') else { return Err(format!("Expected 'name=value', got '{v}'")) };
                let ident = name.chars().next().is_some_and(|c| c == '_' || c.is_alphabetic()) && name.chars().all(|c| c == '_' || c.is_alphanumeric());
                if !ident {
                    return Err(format!("Defined constant name '{name}' must be a valid identifier"));
                }
                if name == "_" {
                    return Err("Defined constant name cannot be an underscore".into());
                }
                if o.defines.iter().any(|(n, _)| n == name) {
                    return Err(format!("Defined constant '{name}' already exists"));
                }
                o.defines.push((name.into(), value.into()));
            }
            ("-collection", Some(v)) => {
                let Some((name, path)) = v.split_once('=') else { return Err(format!("Expected 'name=path', got '{v}'")) };
                if ["base", "core", "vendor", "shared"].contains(&name) || o.collections.iter().any(|(n, _)| n == name) {
                    return Err(format!("Library collection '{name}' already exists"));
                }
                let p = PathBuf::from(path);
                if !p.is_dir() {
                    return Err(format!("Library collection '{name}' path must be a directory, got '{path}'"));
                }
                o.collections.push((name.into(), p));
            }
            ("-file", None) => {}
            ("-export-dependencies", Some(v)) => {
                let make = match v.as_str() {
                    "make" => true,
                    "json" => false,
                    _ => return Err(format!("Invalid export format for -export-dependencies:<string>, got {v}\nValid export formats:\n\tmake\n\tjson")),
                };
                o.export_deps = Some((make, o.export_deps.take().and_then(|d| d.1)));
            }
            ("-export-dependencies-file", Some(v)) => {
                if v.is_empty() {
                    return Err(format!("Invalid -export-dependencies path, got {v}"));
                }
                let p = std::path::absolute(&v).map_err(|e| format!("Invalid -export-dependencies path, got {v} ({e})"))?;
                o.export_deps = Some((o.export_deps.as_ref().is_none_or(|d| d.0), Some(p)));
            }
            // Upstream confines compile-time file access to these roots; Vili does not
            // implement the confinement, so it refuses the option rather than ignore it.
            ("-sandbox-root", _) => return Err("vili: -sandbox-root is not supported by Vili yet (compile-time file access is not confined)".into()),
            ("-extra-linker-flags", Some(v)) => o.linker_flags.extend(v.split_whitespace().map(str::to_string)),
            // Accepted for compatibility: options about optimization, code generation and
            // reporting that do not change what a Vili program does.
            ("-no-bounds-check", None) => o.no_bounds_check = true,
            ("-dynamic-literals", None) => o.dynamic_literals = true,
            ("-no-dynamic-literals", None) => o.dynamic_literals = false,
            ("-microarch", Some(_)) | ("-use-separate-modules", None) | ("-thread-count", Some(_)) | ("-no-threaded-checker", None) => {}
            // Vili does not report unused `-define`s, so there is nothing to ignore.
            ("-ignore-unused-defineables", None) => {}
            ("-show-timings" | "-show-more-timings", None) => eprintln!("vili: warning: {flag} is not supported; use --timings PATH"),
            (f, _) if f.starts_with("-vet") || f == "-strict-style" || f == "-warnings-as-errors" => {
                eprintln!("vili: warning: {f} is not implemented; the code is not vetted")
            }
            ("-no-entry-point", None) => o.no_entry_point = true,
            ("-disable-assert", None) => o.disable_assert = true,
            ("-debug", None) => eprintln!("vili: warning: -debug has no effect; Vili does not generate debug information yet"),
            ("-build-mode", Some(m)) if m == "exe" => {}
            ("-build-mode", Some(m)) => return Err(format!("vili: -build-mode:{m} is not supported by Vili yet (only exe)")),
            ("-target", Some(t)) if t == "darwin_arm64" => {}
            ("-target", Some(t)) => return Err(format!("vili: -target:{t} is not supported by Vili (only darwin_arm64)")),
            ("--emit-oir", None) => o.emit_oir = Some(args.next().ok_or_else(|| missing("--emit-oir"))?),
            ("--emit-oir-opt", None) => o.emit_oir_opt = Some(args.next().ok_or_else(|| missing("--emit-oir-opt"))?),
            ("--timings", None) => o.timings = Some(args.next().ok_or_else(|| missing("--timings"))?.into()),
            ("--keep-obj", None) => o.keep_obj = true,
            ("--runtime", None) => o.runtime = true,
            ("--subset", None) => o.runtime = false,
            ("--check-all", None) => o.check_all = true,
            ("--export-uses", None) => o.export_uses = Some(args.next().ok_or_else(|| missing("--export-uses"))?.into()),
            ("--backend", None) => o.backend = args.next().ok_or_else(|| missing("--backend"))?,
            (f, _) if f.starts_with('-') => return Err(format!("vili: unknown or unsupported option '{a}'")),
            _ if input.is_some() => return Err(format!("vili: more than one input path ('{a}')")),
            _ => input = Some(PathBuf::from(&a)),
        }
    }
    o.input = input.ok_or_else(|| "vili: no input file or directory".to_string())?;
    if o.export_deps.is_some() && !matches!(o.cmd.as_str(), "build" | "run" | "test") {
        return Err(format!("vili: -export-dependencies and -export-dependencies-file apply to 'build', 'run' and 'test' only, not '{}'", o.cmd));
    }
    if o.export_deps.as_ref().is_some_and(|d| d.1.is_none()) {
        return Err("No dependency file specified with `-export-dependencies-file`".into());
    }
    if (o.check_all || o.no_entry_point || o.export_uses.is_some()) && o.cmd != "check" {
        return Err("vili: --check-all, -no-entry-point and --export-uses apply to 'check' only".into());
    }
    if o.cmd == "test" && !o.runtime {
        return Err("vili: 'test' needs base:runtime (do not pass --subset)".into());
    }
    Ok(o)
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
    let o = match parse_args() {
        Ok(o) => o,
        Err(msg) => {
            if !msg.is_empty() {
                eprintln!("{msg}");
            }
            return usage();
        }
    };
    // The Odin libraries must be there before anything is loaded (M5.5: the release layout).
    let lo = o.load_options();
    if !lo.odin_root.join("base/runtime").is_dir() {
        eprintln!(
            "vili: cannot find the Odin libraries: {} has no base/runtime. Set ODIN_ROOT to the \
             directory holding base/ and core/ (Odin dev-2026-12), or reinstall Vili with its lib/ directory.",
            lo.odin_root.display()
        );
        return ExitCode::from(1);
    }
    if let Some(path) = &o.export_uses {
        if o.cmd != "check" {
            return usage();
        }
        let r = vili::export_uses(&o.input, &o.load_options())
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
    let fe = match vili::frontend_with(&o.input, &o.load_options(), &mut t) {
        Ok(fe) => fe,
        Err(msg) => {
            eprintln!("{msg}");
            return ExitCode::from(1);
        }
    };
    for w in &fe.warnings {
        eprintln!("{w}");
    }
    for (dest, opt) in [(&o.emit_oir, false), (&o.emit_oir_opt, true)] {
        let Some(dest) = dest else { continue };
        let text = if opt { oir::print::module_str(&oir::opt::optimize_module(&fe.module).0) } else { oir::print::module_str(&fe.module) };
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
        "run" | "test" => {
            // Into `-out:` if given, else a temporary file removed after the run.
            let temp = o.output.is_none();
            let exe = match &o.output {
                Some(p) => p.clone(),
                None => match temp_path("") {
                    Ok(p) => p,
                    Err(msg) => {
                        eprintln!("{msg}");
                        return ExitCode::from(1);
                    }
                },
            };
            let mut ob = Opts { output: Some(exe.clone()), ..o.clone_for_build() };
            ob.cmd = "build".into();
            if let Err(msg) = build(&ob, &fe, &mut t) {
                if temp {
                    let _ = std::fs::remove_file(&exe);
                }
                eprintln!("{msg}");
                return ExitCode::from(1);
            }
            // A bare file name (`-out:prog`) names a file here, not a program on `PATH`.
            let path = if exe.components().count() == 1 && exe.is_relative() { Path::new(".").join(&exe) } else { exe.clone() };
            let status = Command::new(&path).args(&o.program_args).status();
            if temp {
                let _ = std::fs::remove_file(&exe);
            }
            match status {
                Ok(st) => {
                    use std::os::unix::process::ExitStatusExt;
                    let code = st.code().or_else(|| st.signal().map(|s| 128 + s)).unwrap_or(1);
                    ExitCode::from(code.clamp(0, 255) as u8)
                }
                Err(e) => {
                    eprintln!("vili: cannot run {}: {e}", exe.display());
                    ExitCode::from(1)
                }
            }
        }
        "build" => {
            let r = build(&o, &fe, &mut t);
            let total_ns = wall.elapsed().as_nanos() as u64 + startup_ns;
            if let (Some(path), Ok(link_rss)) = (&o.timings, &r) {
                let json = timings_json(&o.backend, &o.input, startup_ns, startup_instr, &t, total_ns, *link_rss);
                // `-` is standard output, as for `--emit-oir` (M5.5 hardening: it used to
                // create a file named `-`).
                let written =
                    if path.as_os_str() == "-" { std::io::Write::write_all(&mut std::io::stdout(), json.as_bytes()) } else { std::fs::write(path, json) };
                if let Err(e) = written {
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

impl Opts {
    fn clone_for_build(&self) -> Opts {
        Opts {
            cmd: self.cmd.clone(),
            input: self.input.clone(),
            output: self.output.clone(),
            emit_oir: None,
            emit_oir_opt: None,
            timings: None,
            keep_obj: self.keep_obj,
            backend: self.backend.clone(),
            runtime: self.runtime,
            export_uses: None,
            defines: Vec::new(),
            collections: Vec::new(),
            check_all: false,
            no_entry_point: false,
            disable_assert: self.disable_assert,
            no_bounds_check: self.no_bounds_check,
            dynamic_literals: self.dynamic_literals,
            program_args: Vec::new(),
            linker_flags: self.linker_flags.clone(),
            export_deps: self.export_deps.clone(),
        }
    }
}

/// The default executable: the file's or directory's name, in the current directory
/// (as upstream's `odin build`).
fn default_exe(input: &Path) -> PathBuf {
    let canon = input.canonicalize().unwrap_or_else(|_| input.to_path_buf());
    let name = if canon.is_dir() { canon.file_name().map(PathBuf::from) } else { canon.file_stem().map(PathBuf::from) };
    name.unwrap_or_else(|| PathBuf::from("out"))
}

/// Returns the peak RSS of the linker process.
fn build(o: &Opts, fe: &vili::Frontend, t: &mut Timer) -> Result<u64, String> {
    let exe = o.output.clone().unwrap_or_else(|| default_exe(&o.input));
    if exe.is_dir() {
        return Err(format!("vili: the output path {} is a directory; pass -out:FILE", exe.display()));
    }
    // Never replace an input with the executable (M5.5 final audit: `-out:main.odin`
    // overwrote the source; the official compiler refuses, "would overwrite the input").
    // A missing output cannot be an input; otherwise one `stat` per input compares file
    // identities (canonicalizing every runtime and `core` file cost about 6 ms a build).
    let same = |a: &Path, b: &Path| a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(x), Ok(y)) if x == y);
    if let Ok(em) = std::fs::metadata(&exe) {
        use std::os::unix::fs::MetadataExt;
        let inputs = fe.file.file_paths().map(PathBuf::from).chain(fe.foreign_objects.iter().cloned());
        for input in inputs {
            if std::fs::metadata(&input).is_ok_and(|m| m.dev() == em.dev() && m.ino() == em.ino()) {
                return Err(format!("vili: the output path {} would overwrite the input {}", exe.display(), input.display()));
            }
        }
    }
    // The object goes to a new file in the temporary directory, removed whether or not
    // linking succeeds (M5.5, audit A-10: `<exe>.o` was written and then deleted, destroying
    // a file of the user's of that name). `--keep-obj` asks for `<exe>.o` itself, unless
    // that would overwrite an object named by `foreign import`: then `<exe>.vili.o`.
    let obj = if o.keep_obj {
        let mut obj = exe.with_extension("o");
        if fe.foreign_objects.iter().any(|f| same(f, &obj)) {
            obj = PathBuf::from(format!("{}.vili.o", exe.display()));
        }
        obj
    } else {
        temp_object()?
    };
    let r = codegen(&o.backend, &fe.module).and_then(|bytes| {
        t.lap("codegen");
        std::fs::write(&obj, bytes).map_err(|e| format!("vili: cannot write {}: {e}", obj.display()))?;
        t.lap("write_object");
        let mut cmd = Command::new("clang");
        cmd.arg("-arch").arg("arm64").arg(&obj);
        for f in &fe.foreign_objects {
            cmd.arg(f);
        }
        cmd.args(&fe.system_link_args);
        cmd.args(&o.linker_flags);
        cmd.arg("-o").arg(&exe);
        let status = cmd.status().map_err(|e| format!("vili: cannot run clang (the Xcode Command Line Tools provide it): {e}"))?;
        t.lap("link");
        if !status.success() {
            return Err(format!("vili: linking failed ({status})"));
        }
        Ok(())
    });
    if !o.keep_obj {
        let _ = std::fs::remove_file(&obj);
    }
    r?;
    if let Some((make, Some(dest))) = &o.export_deps {
        export_dependencies(*make, dest, &exe, fe)?;
    }
    Ok(sys::peak_rss(false))
}

/// `-export-dependencies` (M7), in upstream's formats (`main.cpp` `export_dependencies`):
/// the program's source files and the files compile-time directives found, each sorted by
/// path. Paths that did not exist are not listed (upstream); Vili still records them in
/// `Frontend::file_deps`.
fn export_dependencies(make: bool, dest: &Path, exe: &Path, fe: &vili::Frontend) -> Result<(), String> {
    let abs = |p: &Path| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf()).to_string_lossy().into_owned();
    // A package with no files for the target has a placeholder part, not a file.
    let mut sources: Vec<String> = fe.file.file_paths().filter(|p| Path::new(p).is_file()).map(|p| abs(Path::new(p))).collect();
    sources.sort();
    sources.dedup();
    let mut loads: Vec<String> = fe.file_deps.iter().filter(|d| d.present && d.access != vili::check::FileAccess::Directory).map(|d| d.path.clone()).collect();
    loads.sort();
    loads.dedup();
    let out = if make {
        // Upstream `make_escape_path`.
        let escape = |p: &str| -> Result<String, String> {
            let mut s = String::new();
            let b: Vec<char> = p.chars().collect();
            for (i, &c) in b.iter().enumerate() {
                if matches!(c, '\n' | '\r' | '\0') {
                    return Err(format!("Cannot write {p} to a make dependency file"));
                }
                if matches!(c, ' ' | '\t' | '#') {
                    s.extend(b[..i].iter().rev().take_while(|&&x| x == '\\').map(|_| '\\'));
                    s.push('\\');
                } else if c == '$' {
                    s.push('$');
                }
                s.push(c);
            }
            Ok(s)
        };
        let mut line = escape(&abs(exe))? + ":";
        let mut len = line.len();
        for p in sources.iter().chain(&loads) {
            if len >= 80 - 2 {
                line.push_str(" \\\n ");
                len = 1;
            }
            let e = escape(p)?;
            line.push(' ');
            line.push_str(&e);
            len += 1 + e.len();
        }
        line + "\n"
    } else {
        let esc = |p: &str| {
            let mut s = String::from("\"");
            for c in p.chars() {
                match c {
                    '"' => s.push_str("\\\""),
                    '\\' => s.push_str("\\\\"),
                    '\n' => s.push_str("\\n"),
                    '\r' => s.push_str("\\r"),
                    '\t' => s.push_str("\\t"),
                    c if (c as u32) < 0x20 => s.push_str(&format!("\\u{:04x}", c as u32)),
                    c => s.push(c),
                }
            }
            s + "\""
        };
        let list = |v: &[String]| v.iter().map(|p| format!("\t\t{}", esc(p))).collect::<Vec<_>>().join(",\n");
        let nl = |v: &[String]| if v.is_empty() { "" } else { "\n" };
        format!("{{\n\t\"source_files\": [\n{}{}\t],\n\t\"load_files\": [\n{}{}\t]\n}}\n", list(&sources), nl(&sources), list(&loads), nl(&loads))
    };
    std::fs::write(dest, out).map_err(|_| format!("Failed to export dependencies to: {}", dest.display()))
}

/// A new, empty file for the object in the temporary directory (`$TMPDIR`).
fn temp_object() -> Result<PathBuf, String> {
    temp_path(".o")
}

/// A new, empty file in the temporary directory (`$TMPDIR`) with extension `ext`.
fn temp_path(ext: &str) -> Result<PathBuf, String> {
    let dir = std::env::temp_dir();
    let pid = std::process::id();
    for i in 0..1000u32 {
        let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
        let p = dir.join(format!("vili-{pid}-{nanos:x}-{i}{ext}"));
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&p) {
            Ok(_) => return Ok(p),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("vili: cannot create a temporary file in {}: {e}", dir.display())),
        }
    }
    Err(format!("vili: cannot create a temporary file in {}", dir.display()))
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
