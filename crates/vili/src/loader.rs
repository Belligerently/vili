//! Program loading (M4): packages, imports, collections and file selection.
//!
//! A program is the input package plus every package it imports, transitively (and, in
//! runtime mode, `base:runtime`). All files of all packages are parsed into one arena
//! ([`crate::ast::File`]); spans are offsets into the concatenated text of the
//! [`SourceFile`], which maps them back to a file and position.
//!
//! Follows upstream (src/parser.cpp `parse_packages`, `determine_path_from_string`,
//! `parse_build_tag`, `parse_file_tag`; src/build_settings.cpp
//! `is_excluded_target_filename`): a package is the `.odin` files of one directory, in
//! file-name order; files whose name ends in another target's `_os`/`_arch` suffix, or
//! whose `#+build` tags exclude the target, or tagged `#+ignore`, are not part of it.
//! Imports are found in every file-scope declaration, including both branches of a
//! file-scope `when` (upstream loads them all).
//!
//! Package identity: the canonical directory path (stable across runs); package
//! indices are assigned in load order, which is deterministic (breadth first, in
//! declaration order).

use crate::ast::{Decl, File};
use crate::intern::FxHashMap;
use crate::parser;
use crate::source::SourceFile;
use std::path::{Path, PathBuf};

/// The compilation target. Vili supports only darwin/arm64.
#[derive(Clone, Copy, Debug)]
pub struct Target {
    pub os: &'static str,
    pub arch: &'static str,
}

pub const DARWIN_ARM64: Target = Target { os: "darwin", arch: "arm64" };

/// Upstream `target_os_names` (lower case) and `target_arch_names`.
const OS_NAMES: [&str; 12] = ["windows", "darwin", "linux", "essence", "freebsd", "haiku", "openbsd", "netbsd", "wasi", "js", "orca", "freestanding"];
const ARCH_NAMES: [&str; 7] = ["amd64", "i386", "arm32", "arm64", "wasm32", "wasm64p32", "riscv64"];

#[derive(Clone, Debug)]
pub struct LoadOptions {
    /// Root of the Odin distribution whose `base`, `core`, `vendor` and `shared`
    /// directories the collections name.
    pub odin_root: PathBuf,
    /// Load `base:runtime` (and use the real startup) instead of subset mode.
    pub runtime: bool,
    pub target: Target,
    /// `odin test` mode (files tagged `#+test` are included).
    pub test: bool,
    /// `-collection:name=path` (M5.5): collections besides `base`, `core`, `vendor` and
    /// `shared`.
    pub collections: Vec<(String, PathBuf)>,
    /// `-define:NAME=value` (M5.5): values of `#config(NAME, default)`.
    pub defines: Vec<(String, String)>,
    /// `--check-all` (M5.5): check every declaration of every package, not only those the
    /// program reaches.
    pub check_all: bool,
    /// `-no-entry-point` (M5.5, `check` only): a package without `main` is not an error.
    pub no_entry_point: bool,
    /// `-disable-assert` (M5.5): `ODIN_DISABLE_ASSERT` is true.
    pub disable_assert: bool,
    /// `-no-bounds-check` (M6.5): `ODIN_NO_BOUNDS_CHECK` is true and no index or slice
    /// is checked.
    pub no_bounds_check: bool,
    /// `-dynamic-literals` (M7): literals of dynamic arrays and maps are allowed in every
    /// file, not only those with `#+feature dynamic-literals`.
    pub dynamic_literals: bool,
}

impl LoadOptions {
    pub fn new(runtime: bool) -> LoadOptions {
        LoadOptions {
            odin_root: default_odin_root(),
            runtime,
            target: DARWIN_ARM64,
            test: false,
            collections: Vec::new(),
            defines: Vec::new(),
            check_all: false,
            no_entry_point: false,
            disable_assert: false,
            no_bounds_check: false,
            dynamic_literals: false,
        }
    }
}

/// The entry point of the test runner `vili test` generates (M5.5).
pub const TEST_ENTRY: &str = "__vili_test_main";

/// The file name of the generated runner (not a `.odin` name, so no source file has it).
pub const TEST_RUNNER_FILE: &str = "(vili test runner)";

/// The `@(test)` procedures among the top-level declarations of a parsed package, each
/// with whether it is declared in a file-scope `when` branch (M7.5: those were not found;
/// tests/core/crypto declares four in `when !testing.INLINE`). Which branch is taken is
/// known only once the package is checked, so the runner refers to such a test only when
/// `#defined`.
fn test_procs(f: &File) -> Vec<(String, bool)> {
    fn walk(f: &File, decls: &[u32], in_when: bool, v: &mut Vec<(String, bool)>) {
        for &di in decls {
            match &f.decls[di as usize] {
                Decl::Proc { name, attrs, lit } if attrs.iter().any(|a| f.str(a.name.sym) == "test") && lit.body.is_some() => {
                    let n = f.str(name.sym).to_string();
                    match v.iter_mut().find(|(m, _)| *m == n) {
                        // Declared in both branches of a `when`, or also outside one.
                        Some(e) => e.1 &= in_when,
                        None => v.push((n, in_when)),
                    }
                }
                Decl::When { then_, else_, .. } => {
                    walk(f, then_, true, v);
                    walk(f, else_, true, v);
                }
                _ => {}
            }
        }
    }
    let mut v = Vec::new();
    walk(f, &f.top, false, &mut v);
    v
}

/// The source of `vili test`'s runner, added to the tested package (M5.5; M7.5 rework).
/// It is not upstream's runner (`core:testing/runner.odin`, which runs tests on a thread
/// pool and recovers from signals with per-thread handlers); it keeps upstream's
/// per-test behaviour where Vili can:
/// - each `@(test)` procedure gets a fresh `testing.T`, a logger that counts errors (as
///   upstream's `test_logger_proc`), a random generator seeded with the run's seed, a freed
///   temporary allocator, and (M7.5) upstream's per-test allocator: a tracking allocator
///   over a rollback stack when `ODIN_TEST_TRACK_MEMORY` (default true), so
///   `testing.expect_leaks` works and leaks and bad frees are reported after the test
///   (as warnings, or as failures with `ODIN_TEST_FAIL_ON_BAD_MEMORY`);
/// - (M7.5) each test runs in its own forked process, so a panic, failed assertion or
///   signal fails that test and the run continues; `testing.expect_assert` and
///   `expect_signal` are honoured by signal handlers in that process, with upstream's
///   matching rules (`signal_handler_libc.odin`);
/// - (M7.5) `ODIN_TEST_NAMES` selects tests (`name` or `package.name`, comma-separated);
///   `ODIN_TEST_LOG_LEVEL` sets the lowest level logged;
/// - tests run one at a time, in source order; the summary counts passed and failed tests,
///   and the exit status is 1 if any failed.
///
/// As under `odin test`, `ODIN_TEST` is true, so the runtime defines no `main`: the
/// runner's own C `main` does what the runtime's does (arguments, context,
/// `_startup_runtime`) and runs the tests (M5.5 hardening; upstream
/// `lb_create_main_procedure`).
fn test_runner_source(pkg: &str, tests: &[(String, bool)]) -> String {
    let mut table = String::new();
    for (t, in_when) in tests {
        if *in_when {
            table.push_str(&format!("\t{{\"{t}\", {t} when #defined({t}) else nil}},\n"));
        } else {
            table.push_str(&format!("\t{{\"{t}\", {t}}},\n"));
        }
    }
    TEST_RUNNER_TEMPLATE.replace("@PKG@", pkg).replace("@N@", &tests.len().to_string()).replace("@TESTS@", &table)
}

/// The runner (see [`test_runner_source`]); `@PKG@`, `@N@` and `@TESTS@` are filled in.
/// It reads `core:testing`'s package-private configuration and expected-failure state,
/// which upstream's runner, part of that package, uses; the checker lets this file (and
/// no source file) do so.
const TEST_RUNNER_TEMPLATE: &str = r#"package @PKG@

import __vili_testing "core:testing"
import __vili_fmt "core:fmt"
import __vili_mem "core:mem"
import __vili_rand "core:math/rand"
import __vili_runtime "base:runtime"
import __vili_intrinsics "base:intrinsics"

foreign import __vili_libc "system:System"
@(private="file")
foreign __vili_libc {
	@(link_name="exit") __vili_exit :: proc "c" (status: i32) -> ! ---
	@(link_name="_exit") __vili_exit_now :: proc "c" (status: i32) -> ! ---
	@(link_name="fork") __vili_fork :: proc "c" () -> i32 ---
	@(link_name="waitpid") __vili_waitpid :: proc "c" (pid: i32, status: ^i32, options: i32) -> i32 ---
	@(link_name="signal") __vili_signal :: proc "c" (sig: i32, handler: proc "c" (i32)) -> rawptr ---
	@(link_name="write") __vili_write :: proc "c" (fd: i32, buf: rawptr, n: uint) -> int ---
	@(link_name="fflush") __vili_fflush :: proc "c" (f: rawptr) -> i32 ---
}

@(private="file")
__vili_tests := [@N@]struct{name: string, p: proc(^__vili_testing.T)}{
@TESTS@}

// Exit statuses of a test's process.
@(private="file") __VILI_PASSED :: 0
@(private="file") __VILI_FAILED :: 1
@(private="file") __VILI_STOPPED :: 2

@(private="file")
__vili_test_logger :: proc(data: rawptr, level: __vili_runtime.Logger_Level, text: string, options: __vili_runtime.Logger_Options, location := #caller_location) {
	t := cast(^__vili_testing.T)data
	if level >= .Error {
		t.error_count += 1
	}
	__vili_fmt.eprintfln("[%v] %v(%v:%v): %v", level, location.file_path, location.line, location.column, text)
}

@(private="file")
__vili_puts :: proc "contextless" (s: string) {
	__vili_write(2, raw_data(s), len(s))
}

// A signal in a test's process (upstream `stop_test_callback`): the test passes if it
// expected this signal, or the assertion that raised it.
@(private="file")
__vili_stop :: proc "c" (sig: i32) {
	expected := &__vili_testing.local_test_expected_failures
	raised := &__vili_testing.local_test_assertion_raised
	passed := false
	if raised.location != {} {
		for i in 0 ..< expected.location_count {
			if expected.locations[i] == raised.location {
				passed = true
			}
		}
	}
	if raised.message != "" {
		for i in 0 ..< expected.message_count {
			if expected.messages[i] == raised.message {
				passed = true
			}
		}
	}
	if expected.signal == sig {
		passed = true
	}
	if !passed {
		buf: [24]u8
		n := len(buf)
		for v := sig; ; v /= 10 {
			n -= 1
			buf[n] = u8('0' + v % 10)
			if v < 10 {
				break
			}
		}
		__vili_puts("[vili test] the test was stopped by signal ")
		__vili_puts(string(buf[n:]))
		__vili_puts("\n")
	}
	__vili_exit_now(passed ? __VILI_PASSED : __VILI_STOPPED)
}

// Run one test in this process; returns whether it passed.
@(private="file")
__vili_run_one :: proc(name: string, p: proc(^__vili_testing.T), seed: u64) -> bool {
	t: __vili_testing.T
	t.seed = seed
	context.assertion_failure_proc = __vili_testing.test_assertion_failure_proc
	context.logger = __vili_runtime.Logger{__vili_test_logger, &t, __vili_testing.get_log_level(), {}}
	rng: __vili_rand.Xoshiro256_Random_State
	context.random_generator = {__vili_rand.xoshiro256_random_generator_proc, &rng}
	__vili_rand.reset(seed)
	stack: __vili_mem.Rollback_Stack
	if err := __vili_mem.rollback_stack_init(&stack, __vili_testing.PER_THREAD_MEMORY); err != nil {
		__vili_fmt.eprintfln("[vili test] could not allocate the test's memory: %v", err)
		return false
	}
	tracker: __vili_mem.Tracking_Allocator
	when __vili_testing.TRACKING_MEMORY {
		__vili_mem.tracking_allocator_init(&tracker, __vili_mem.rollback_stack_allocator(&stack))
		tracker.bad_free_callback = __vili_mem.tracking_allocator_bad_free_callback_add_to_array
		context.allocator = __vili_mem.tracking_allocator(&tracker)
	} else {
		context.allocator = __vili_mem.rollback_stack_allocator(&stack)
	}
	free_all(context.temp_allocator)
	p(&t)
	expected := &__vili_testing.local_test_expected_failures
	if expected.signal != 0 || expected.message_count + expected.location_count > 0 {
		__vili_fmt.eprintfln("[vili test] `@PKG@.%v` returned without the assertion or signal it expected.", name)
		t.error_count += 1
	}
	for i := len(t.cleanups) - 1; i >= 0; i -= 1 {
		c := t.cleanups[i]
		context = c.ctx
		c.procedure(c.user_data)
	}
	delete(t.cleanups)
	when __vili_testing.TRACKING_MEMORY {
		leaks := len(tracker.allocation_map)
		bad_frees := len(tracker.bad_free_array)
		if leaks + bad_frees > 0 || __vili_testing.ALWAYS_REPORT_MEMORY {
			level := "Warning"
			when __vili_testing.FAIL_ON_BAD_MEMORY {
				level = "Error"
				t.error_count += leaks + bad_frees
			}
			__vili_fmt.eprintfln("[%v] memory of `@PKG@.%v`: %v leak(s), %v bad free(s); %v of %v bytes still allocated, peak %v, %v frees of %v allocations",
				level, name, leaks, bad_frees, tracker.current_memory_allocated, tracker.total_memory_allocated,
				tracker.peak_memory_allocated, tracker.total_free_count, tracker.total_allocation_count)
			for ptr, entry in tracker.allocation_map {
				__vili_fmt.eprintfln("        +++ leak %v bytes @ %p [%v:%v:%v()]", entry.size, ptr, entry.location.file_path, entry.location.line, entry.location.procedure)
			}
			for entry in tracker.bad_free_array {
				__vili_fmt.eprintfln("        +++ bad free @ %p [%v:%v:%v()]", entry.memory, entry.location.file_path, entry.location.line, entry.location.procedure)
			}
		}
	}
	return t.error_count == 0
}

// Run one test in a child process (M7.5): its crash or failed assertion ends only that
// process. If `fork` fails the test runs in this process.
@(private="file")
__vili_run_test :: proc(name: string, p: proc(^__vili_testing.T), seed: u64) -> bool {
	__vili_fflush(nil)
	pid := __vili_fork()
	if pid == 0 {
		for sig in ([?]i32{4, 5, 8, 10, 11}) { // SIGILL, SIGTRAP, SIGFPE, SIGBUS, SIGSEGV
			__vili_signal(sig, __vili_stop)
		}
		ok := __vili_run_one(name, p, seed)
		__vili_fflush(nil)
		__vili_exit_now(ok ? __VILI_PASSED : __VILI_FAILED)
	}
	ok: bool
	if pid < 0 {
		ok = __vili_run_one(name, p, seed)
	} else {
		status: i32
		for __vili_waitpid(pid, &status, 0) < 0 {}
		if status & 0x7f == 0 {
			ok = (status >> 8) & 0xff == __VILI_PASSED
		} else {
			__vili_fmt.eprintfln("[vili test] the test's process was terminated by signal %v", status & 0x7f)
		}
	}
	__vili_fmt.printfln("[vili test] %v.%v ... %v", "@PKG@", name, ok ? "ok" : "FAILED")
	return ok
}

@(private="file", link_name="main", linkage="strong", require)
__vili_test_c_main :: proc "c" (argc: i32, argv: [^]cstring) -> i32 {
	__vili_runtime.args__ = argv[:argc]
	context = __vili_runtime.default_context()
	#force_no_inline __vili_runtime._startup_runtime()
	__vili_intrinsics.__entry_point()
	#force_no_inline __vili_runtime._cleanup_runtime()
	return 0
}

// Whether test `name` is selected by `ODIN_TEST_NAMES` (upstream: `name` or `pkg.name`).
@(private="file")
__vili_selected :: proc(name: string) -> bool {
	list := __vili_testing.TEST_NAMES
	if list == "" {
		return true
	}
	start := 0
	for i in 0 ..= len(list) {
		if i == len(list) || list[i] == ',' {
			sel := list[start:i]
			start = i + 1
			PREFIX :: "@PKG@."
			if sel == name || len(sel) > len(PREFIX) && sel[:len(PREFIX)] == PREFIX && sel[len(PREFIX):] == name {
				return true
			}
		}
	}
	return false
}

__vili_test_main :: proc() {
	seed := __vili_testing.SHARED_RANDOM_SEED
	if seed == 0 {
		seed = u64(__vili_intrinsics.read_cycle_counter())
	}
	n := 0
	for test in __vili_tests {
		if test.p != nil && __vili_selected(test.name) {
			n += 1
		}
	}
	if n == 0 {
		__vili_fmt.eprintfln("[vili test] no test of package @PKG@ is selected by ODIN_TEST_NAMES=%q", __vili_testing.TEST_NAMES)
		__vili_exit(1)
	}
	__vili_fmt.printfln("[vili test] running %v test(s) of package %v", n, "@PKG@")
	failed := 0
	for test in __vili_tests {
		if test.p != nil && __vili_selected(test.name) && !__vili_run_test(test.name, test.p, seed) {
			failed += 1
		}
	}
	__vili_fmt.printfln("[vili test] %v passed, %v failed", n - failed, failed)
	__vili_exit(failed > 0 ? 1 : 0)
}
"#;

/// Where the Odin libraries (`base`, `core`, ...) are: `ODIN_ROOT` from the environment;
/// else `lib/vili/odin` next to the executable's `bin` directory (the release layout,
/// M5.5); else, in a development build, the pinned upstream checkout of this repository
/// (`third_party/odin`). A release build (`--cfg vili_release`) contains no path of the
/// machine it was built on.
pub fn default_odin_root() -> PathBuf {
    if let Some(r) = std::env::var_os("ODIN_ROOT") {
        return PathBuf::from(r);
    }
    if let Some(r) = installed_odin_root() {
        return r;
    }
    #[cfg(not(vili_release))]
    {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../third_party/odin")
    }
    #[cfg(vili_release)]
    {
        // Missing: the path an installation would have, for the error message.
        installed_root_path().unwrap_or_else(|| PathBuf::from("lib/vili/odin"))
    }
}

/// `PREFIX/lib/vili/odin` for an executable at `PREFIX/bin/vili` (symbolic links resolved).
fn installed_root_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    Some(exe.parent()?.parent()?.join("lib/vili/odin"))
}

/// The installed library root, when it holds `base/runtime`.
fn installed_odin_root() -> Option<PathBuf> {
    installed_root_path().filter(|root| root.join("base/runtime").is_dir())
}

/// What an `import` declaration names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImportTarget {
    Package(usize),
    /// `base:intrinsics` (built into the compiler; upstream `intrinsics_pkg`).
    Intrinsics,
    /// `base:builtin` (built into the compiler; upstream `builtin_pkg`).
    Builtin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PackageKind {
    /// The input package.
    Init,
    /// `base:runtime`.
    Runtime,
    Normal,
}

#[derive(Clone, Debug)]
pub struct PackageInfo {
    /// Canonical directory (the package's identity).
    pub dir: PathBuf,
    pub kind: PackageKind,
}

pub struct Program {
    pub source: SourceFile,
    pub ast: File,
    pub packages: Vec<PackageInfo>,
    /// Target of each `import` declaration, keyed by its index in `ast.decls`.
    pub imports: FxHashMap<u32, ImportTarget>,
    /// Package index of `base:runtime` (runtime mode).
    pub runtime: Option<usize>,
    pub options: LoadOptions,
}

/// A loading error: the file (or directory) it concerns, an offset into the program
/// text if it is a source position, and the rendered message.
fn io_err(p: &Path, msg: impl std::fmt::Display) -> String {
    format!("{}(1:1) Error: [io] {msg}", p.display())
}

/// Upstream `is_excluded_target_filename`.
pub fn excluded_by_name(file_name: &str, t: Target) -> bool {
    let name = file_name.strip_suffix(".odin").unwrap_or(file_name);
    if name.starts_with('.') {
        return true;
    }
    let Some(i) = name.rfind('_') else { return false };
    let str1 = &name[i + 1..];
    let rest = &name[..i];
    let str2 = rest.rfind('_').map_or(rest, |j| &rest[j + 1..]);
    let os = |s: &str| OS_NAMES.contains(&s);
    let arch = |s: &str| ARCH_NAMES.contains(&s);
    if os(str1) && arch(str2) {
        str1 != t.os || str2 != t.arch
    } else if arch(str1) && os(str2) {
        str1 != t.arch || str2 != t.os
    } else if os(str1) {
        str1 != t.os
    } else if arch(str1) {
        str1 != t.arch
    } else {
        false
    }
}

/// The `#+...` tags before a file's package clause (comments and blank lines skipped),
/// as upstream reads them: lower-case text after `#+`, up to the end of the line.
pub fn scan_file_tags(text: &str) -> Vec<String> {
    let mut tags = Vec::new();
    let mut in_block = 0usize;
    for line in text.lines() {
        let mut l = line.trim();
        if in_block > 0 {
            match l.find("*/") {
                Some(i) => {
                    in_block -= 1;
                    l = l[i + 2..].trim();
                }
                None => continue,
            }
        }
        if l.is_empty() || l.starts_with("//") {
            continue;
        }
        if l.starts_with("/*") {
            if !l.contains("*/") {
                in_block += 1;
            }
            continue;
        }
        if let Some(tag) = l.strip_prefix("#+") {
            let tag = tag.split("//").next().unwrap_or("").trim();
            tags.push(tag.to_ascii_lowercase());
            continue;
        }
        break;
    }
    tags
}

/// Upstream `parse_build_tag`: comma-separated alternatives, each a space-separated
/// conjunction of (possibly `!`-negated) OS and architecture names.
pub fn build_tag_matches(value: &str, t: Target) -> bool {
    let value = value.trim();
    if value.is_empty() {
        return true;
    }
    let mut any = false;
    for group in value.split(',') {
        let mut ok = true;
        for p in group.split_whitespace() {
            let (neg, p) = match p.strip_prefix('!') {
                Some(r) => (true, r),
                None => (false, p),
            };
            if p == "ignore" {
                ok = false;
                continue;
            }
            // `darwin:ios` style subtargets: Vili's target is the default subtarget.
            let (base, sub) = p.split_once(':').map_or((p, None), |(a, b)| (a, Some(b)));
            let default_sub = sub.is_none_or(|s| s.eq_ignore_ascii_case("generic"));
            if OS_NAMES.contains(&base) {
                let same = base == t.os && default_sub;
                ok &= if neg { !same } else { same };
            } else if ARCH_NAMES.contains(&base) {
                ok &= if neg { base != t.arch } else { base == t.arch };
            }
        }
        any |= ok;
    }
    any
}

/// Upstream `parse_file_tag`: whether a file with these tags is part of its package.
pub fn tags_include(tags: &[String], opts: &LoadOptions) -> bool {
    for tag in tags {
        if tag.starts_with("build-project-name") {
            continue;
        } else if let Some(rest) = tag.strip_prefix("build") {
            if !build_tag_matches(rest, opts.target) {
                return false;
            }
        } else if tag.starts_with("test") {
            if !opts.test {
                return false;
            }
        } else if tag.starts_with("ignore") {
            return false;
        }
    }
    true
}

struct Loader {
    opts: LoadOptions,
    text: String,
    /// Start offset in `text` and path of every file.
    parts: Vec<(u32, String)>,
    ast: File,
    packages: Vec<PackageInfo>,
    by_dir: FxHashMap<PathBuf, usize>,
    /// Package by the path an import resolved to (before `canonicalize`).
    by_path: FxHashMap<PathBuf, usize>,
    imports: FxHashMap<u32, ImportTarget>,
}

impl Loader {
    /// The source text so far as a [`SourceFile`] (for rendering a diagnostic).
    fn render(&self, d: crate::source::Diag) -> String {
        let sf = SourceFile::with_parts("program".into(), self.text.clone(), self.parts.clone());
        d.render(&sf)
    }

    /// Load the package in `dir` (or the single file `dir`), if not loaded yet.
    fn add_package(&mut self, path: &Path, kind: PackageKind) -> Result<usize, String> {
        // An import path seen before names the same package (M5.5: `canonicalize` was a
        // tenth of loading `core:fmt`, once per import declaration).
        if let Some(&i) = self.by_path.get(path) {
            return Ok(i);
        }
        let canon = path.canonicalize().map_err(|e| io_err(path, e))?;
        if let Some(&i) = self.by_dir.get(&canon) {
            self.by_path.insert(path.to_path_buf(), i);
            return Ok(i);
        }
        let is_dir = canon.is_dir();
        let mut files: Vec<PathBuf> = if is_dir {
            let mut v: Vec<PathBuf> = std::fs::read_dir(&canon)
                .map_err(|e| io_err(path, e))?
                .filter_map(|e| e.ok())
                // The entry's own type (no extra `stat`); a symbolic link is followed.
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file() || (t.is_symlink() && e.path().is_file())))
                .map(|e| e.path())
                .filter(|p| p.extension().is_some_and(|x| x == "odin"))
                .filter(|p| !excluded_by_name(&p.file_name().unwrap().to_string_lossy(), self.opts.target))
                .collect();
            v.sort();
            v
        } else {
            vec![canon.clone()]
        };
        let mut texts = Vec::new();
        let named_files = !files.is_empty();
        let mut excluded_pkg_name: Option<String> = None;
        for p in files.drain(..) {
            let t = std::fs::read_to_string(&p).map_err(|e| io_err(&p, e))?;
            if is_dir && !tags_include(&scan_file_tags(&t), &self.opts) {
                if excluded_pkg_name.is_none() {
                    excluded_pkg_name = package_name_of(&t);
                }
                continue;
            }
            texts.push((p, t));
        }
        if texts.is_empty() {
            // Upstream (`parse_import`) refuses a directory only when no file survives the
            // file-name filter (`_linux`, `_amd64`, ...). Files excluded by `#+build` tags
            // still make a package, which then declares nothing (M5: `core:sync` imports
            // the amd64-only `core:sys/valgrind` on every target).
            match (named_files, excluded_pkg_name) {
                (true, Some(name)) => texts.push((canon.join("(no files for this target)"), format!("package {name}\n"))),
                _ => return Err(io_err(path, "no .odin files for this target in the directory")),
            }
        }
        // `vili test` (M5.5): the initial package gets a generated runner of its `@(test)`
        // procedures, found by parsing the package once on its own.
        if kind == PackageKind::Init && self.opts.test {
            let mut probe = File::default();
            let mut text = String::new();
            let mut starts = Vec::new();
            for (_, t) in &texts {
                starts.push(text.len() as u32);
                text.push_str(t);
                text.push('\n');
            }
            let parts: Vec<(String, String)> = texts.iter().map(|(p, t)| (p.display().to_string(), t.clone())).collect();
            parser::parse_into(&mut probe, &text, &starts).map_err(|d| d.render(&SourceFile::package("package".into(), parts)))?;
            let tests = test_procs(&probe);
            if tests.is_empty() {
                return Err(io_err(path, "no '@(test)' procedures in the package"));
            }
            let pkg_name = texts.iter().find_map(|(_, t)| package_name_of(t)).unwrap_or_else(|| "main".into());
            texts.push((canon.join(TEST_RUNNER_FILE), test_runner_source(&pkg_name, &tests)));
        }
        let mut starts = Vec::new();
        for (p, t) in texts {
            starts.push(self.text.len() as u32);
            self.text.push_str(&t);
            self.text.push('\n');
            self.parts.push((*starts.last().unwrap(), p.display().to_string()));
        }
        let pkg = parser::parse_into(&mut self.ast, &self.text, &starts).map_err(|d| self.render(d))?;
        debug_assert_eq!(pkg, self.packages.len());
        let dir = if is_dir { canon.clone() } else { canon.parent().map_or(canon.clone(), Path::to_path_buf) };
        self.packages.push(PackageInfo { dir, kind });
        self.by_dir.insert(canon, pkg);
        self.by_path.insert(path.to_path_buf(), pkg);
        Ok(pkg)
    }

    /// Upstream `determine_path_from_string`: `collection:path` or a path relative to
    /// the importing package's directory.
    fn resolve(&self, from: usize, path: &str) -> Result<Option<PathBuf>, String> {
        if let Some((coll, rest)) = path.split_once(':') {
            let root = match coll {
                "base" | "core" | "vendor" | "shared" => self.opts.odin_root.join(coll),
                _ => match self.opts.collections.iter().find(|(n, _)| n == coll) {
                    Some((_, p)) => p.clone(),
                    None => return Err(format!("Unknown library collection: '{coll}'")),
                },
            };
            return Ok(Some(root.join(rest)));
        }
        Ok(Some(self.packages[from].dir.join(path)))
    }

    /// Load every package the declarations of package `pkg` import.
    fn load_imports(&mut self, pkg: usize) -> Result<(), String> {
        let decls: Vec<u32> = (0..self.ast.decls.len() as u32).filter(|&d| self.ast.decl_pkg(d as usize) == pkg).collect();
        for di in decls {
            let Decl::Import { path, path_span, .. } = &self.ast.decls[di as usize] else { continue };
            let (path, span) = (path.clone(), *path_span);
            let target = match path.as_str() {
                "base:intrinsics" => ImportTarget::Intrinsics,
                "base:builtin" => ImportTarget::Builtin,
                _ => {
                    let err = |m: String| self.render(crate::source::Diag::new(span, crate::source::Category::Undeclared, m));
                    let dir = self.resolve(pkg, &path).map_err(err)?.expect("resolved path");
                    if !dir.is_dir() {
                        let m = format!("Path does not exist: {}", dir.display());
                        return Err(self.render(crate::source::Diag::new(span, crate::source::Category::Undeclared, m)));
                    }
                    let kind = if path == "base:runtime" { PackageKind::Runtime } else { PackageKind::Normal };
                    ImportTarget::Package(self.add_package(&dir, kind)?)
                }
            };
            self.imports.insert(di, target);
        }
        Ok(())
    }
}

/// Load the program rooted at `path` (a package directory or a single file).
pub fn load(path: &Path, opts: &LoadOptions) -> Result<Program, String> {
    let mut l = Loader {
        opts: opts.clone(),
        text: String::new(),
        parts: Vec::new(),
        ast: File::default(),
        packages: Vec::new(),
        by_dir: FxHashMap::default(),
        by_path: FxHashMap::default(),
        imports: FxHashMap::default(),
    };
    if !path.exists() {
        return Err(io_err(path, "No such file or directory"));
    }
    l.add_package(path, PackageKind::Init)?;
    let runtime = if opts.runtime { Some(l.add_package(&opts.odin_root.join("base/runtime"), PackageKind::Runtime)?) } else { None };
    let mut next = 0;
    while next < l.packages.len() {
        l.load_imports(next)?;
        next += 1;
    }
    let source = SourceFile::with_parts(path.display().to_string(), l.text, l.parts);
    Ok(Program { source, ast: l.ast, packages: l.packages, imports: l.imports, runtime, options: l.opts })
}

/// The name in a file's `package` clause (the first line starting with `package`, after
/// comments and file tags).
fn package_name_of(text: &str) -> Option<String> {
    text.lines().map(str::trim).find_map(|l| {
        let rest = l.strip_prefix("package")?;
        if !rest.starts_with(char::is_whitespace) {
            return None;
        }
        let name: String = rest.trim().chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        (!name.is_empty()).then_some(name)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_name_suffixes() {
        let t = DARWIN_ARM64;
        assert!(!excluded_by_name("core.odin", t));
        assert!(!excluded_by_name("os_specific_darwin.odin", t));
        assert!(excluded_by_name("os_specific_linux.odin", t));
        assert!(excluded_by_name("udivmod128_amd64.odin", t));
        assert!(!excluded_by_name("procs_darwin.odin", t));
        assert!(excluded_by_name("procs_windows_amd64.odin", t));
        assert!(!excluded_by_name("x_darwin_arm64.odin", t));
        assert!(excluded_by_name(".hidden.odin", t));
        assert!(!excluded_by_name("heap_allocator_unix.odin", t));
    }

    #[test]
    fn build_tags() {
        let t = DARWIN_ARM64;
        assert!(build_tag_matches(" darwin, linux", t));
        assert!(!build_tag_matches(" linux, windows", t));
        assert!(build_tag_matches(" !windows", t));
        assert!(!build_tag_matches(" darwin amd64", t));
        assert!(build_tag_matches(" darwin arm64, linux", t));
        assert!(!build_tag_matches(" !darwin", t));
        assert!(!build_tag_matches(" darwin:ios", t));
        assert_eq!(scan_file_tags("// c\n#+build linux, darwin\n#+private\npackage x\n#+build no"), vec!["build linux, darwin", "private"]);
    }
}
