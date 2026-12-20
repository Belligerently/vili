//! The command line added in M5.5: `-define:`, `-collection:`, `run`, `test`,
//! `--check-all`, and the Odin option spellings. Programs that need `base:runtime` are
//! linked with clang (the Xcode Command Line Tools), as every build is.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn vili() -> Command {
    Command::new(env!("CARGO_BIN_EXE_vili"))
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("vili-cli-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn text(o: &Output) -> (String, String) {
    (String::from_utf8_lossy(&o.stdout).into_owned(), String::from_utf8_lossy(&o.stderr).into_owned())
}

const CONFIG: &str = r#"package main

import "core:fmt"

Mode :: enum { Fast, Slow }

NAME  :: #config(NAME, "default")
COUNT :: #config(COUNT, 3)
SMALL :: #config(SMALL, u8(1))
RATIO :: #config(RATIO, 0.5)
ON    :: #config(ON, false)
MODE  :: #config(MODE, Mode.Fast)

main :: proc() {
	fmt.println(NAME, COUNT, SMALL, RATIO, ON, MODE)
}
"#;

#[test]
#[cfg_attr(not(any(feature = "native", feature = "cranelift")), ignore = "builds executables: needs a code generator")]
fn define_sets_config_values() {
    let d = scratch("define");
    write(&d.join("cfg/main.odin"), CONFIG);
    let exe = d.join("cfg.exe");
    let o = vili()
        .arg("run")
        .arg(d.join("cfg"))
        .args(["-define:NAME=hello", "-define:COUNT=0x10", "-define:SMALL=200", "-define:RATIO=2.25", "-define:ON=true", "-define:MODE=Slow"])
        .arg(format!("-out:{}", exe.display()))
        .output()
        .unwrap();
    let (out, err) = text(&o);
    assert!(o.status.success(), "{err}");
    // As official dev-2026-12 prints it.
    assert_eq!(out, "hello 16 200 2.25 true Slow\n");
    let o = vili().arg("run").arg(d.join("cfg")).arg(format!("-out:{}", exe.display())).output().unwrap();
    assert_eq!(text(&o).0, "default 3 1 0.5 false Fast\n");
    // Invalid values: the diagnostics of official dev-2026-12, at the `#config` name.
    for (flag, msg) in [
        ("-define:SMALL=300", "Cannot convert numeric value '300' to 'u8'"),
        ("-define:ON=yes", "-define:ON=yes is not a valid 'untyped bool' for '#config', expected 'true' or 'false'"),
        ("-define:MODE=Medium", "-define:MODE=Medium does not name a field of 'Mode' for '#config'"),
        ("-define:COUNT=abc", "-define:COUNT=abc is not a valid 'untyped integer' for '#config', expected a number literal"),
    ] {
        let o = vili().arg("check").arg(d.join("cfg")).arg(flag).output().unwrap();
        let err = text(&o).1;
        assert!(!o.status.success() && err.contains(msg), "{flag}: {err}");
    }
    // Malformed options.
    for (flag, msg) in [("-define:X", "Expected 'name=value'"), ("-define:1X=2", "must be a valid identifier"), ("-define:_=2", "cannot be an underscore")] {
        let o = vili().arg("check").arg(d.join("cfg")).arg(flag).output().unwrap();
        let err = text(&o).1;
        assert_eq!(o.status.code(), Some(2), "{flag}");
        assert!(err.contains(msg), "{flag}: {err}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
#[cfg_attr(not(any(feature = "native", feature = "cranelift")), ignore = "builds executables: needs a code generator")]
fn collection_resolves_imports() {
    let d = scratch("collection");
    write(&d.join("libs/greet/greet.odin"), "package greet\n\nhello :: proc(name: string) -> string { return name }\n");
    write(
        &d.join("app/main.odin"),
        "package app\n\nimport \"core:fmt\"\nimport \"libs:greet\"\n\nmain :: proc() {\n\tfmt.println(\"hi\", greet.hello(\"there\"))\n}\n",
    );
    let exe = d.join("app.exe");
    let o = vili()
        .arg("run")
        .arg(d.join("app"))
        .arg(format!("-collection:libs={}", d.join("libs").display()))
        .arg(format!("-out:{}", exe.display()))
        .output()
        .unwrap();
    assert!(o.status.success(), "{}", text(&o).1);
    assert_eq!(text(&o).0, "hi there\n");
    let o = vili().arg("check").arg(d.join("app")).output().unwrap();
    assert!(text(&o).1.contains("Unknown library collection: 'libs'"));
    for (flag, msg) in [("-collection:core=/", "already exists"), ("-collection:x=/nonexistent/dir", "must be a directory")] {
        let o = vili().arg("check").arg(d.join("app")).arg(flag).output().unwrap();
        assert_eq!(o.status.code(), Some(2));
        assert!(text(&o).1.contains(msg), "{flag}");
    }
    let _ = std::fs::remove_dir_all(&d);
}

const TESTS: &str = r#"package mylib

import "core:testing"

add :: proc(a, b: int) -> int { return a + b }

@(test)
test_add :: proc(t: ^testing.T) {
	testing.expect_value(t, add(1, 1), 2)
	testing.expect(t, add(2, 2) == 4, "two plus two")
}

@(test)
test_cleanup :: proc(t: ^testing.T) {
	testing.cleanup(t, proc(p: rawptr) { (^int)(p)^ = 0 }, rawptr(&counter))
	counter = 5
}

counter: int
"#;

#[test]
#[cfg_attr(not(any(feature = "native", feature = "cranelift")), ignore = "builds executables: needs a code generator")]
fn test_command_runs_test_procedures() {
    let d = scratch("test");
    write(&d.join("pass/lib.odin"), TESTS);
    let o = vili().arg("test").arg(d.join("pass")).output().unwrap();
    let (out, err) = text(&o);
    assert!(o.status.success(), "{out}{err}");
    assert!(out.contains("mylib.test_add ... ok") && out.contains("mylib.test_cleanup ... ok") && out.contains("2 passed, 0 failed"), "{out}");
    write(&d.join("fail/lib.odin"), &TESTS.replace("add(1, 1), 2)", "add(1, 1), 3)"));
    let o = vili().arg("test").arg(d.join("fail")).output().unwrap();
    let (out, err) = text(&o);
    assert_eq!(o.status.code(), Some(1), "{out}{err}");
    assert!(out.contains("mylib.test_add ... FAILED") && out.contains("1 passed, 1 failed"), "{out}");
    assert!(err.contains("expected add(1, 1) to be 3, got 2"), "{err}");
    // A package without tests.
    write(&d.join("none/lib.odin"), "package none\n\nf :: proc() {}\n");
    let o = vili().arg("test").arg(d.join("none")).output().unwrap();
    assert!(!o.status.success());
    let _ = std::fs::remove_dir_all(&d);
}

const ODIN_TEST_PKG: &str = r#"package modes

import "core:fmt"
import "core:os"
import "core:testing"

started: int

@(init)
init :: proc "contextless" () { started = 7 }

when ODIN_TEST {
	MODE :: "test"
} else {
	MODE :: "build"
}

main :: proc() {
	fmt.println(MODE, ODIN_TEST, started)
}

@(test)
test_mode :: proc(t: ^testing.T) {
	fmt.println("mode", MODE, ODIN_TEST, started, len(os.args) > 0)
	testing.expect(t, ODIN_TEST)
}
"#;

/// M5.5 hardening: `ODIN_TEST` is true under `vili test`, as under `odin test`; the
/// runner then defines `main` itself, after the runtime's startup (`@(init)`, arguments).
#[test]
#[cfg_attr(not(any(feature = "native", feature = "cranelift")), ignore = "builds executables: needs a code generator")]
fn odin_test_is_true_under_test() {
    let d = scratch("odin-test");
    write(&d.join("modes/modes.odin"), ODIN_TEST_PKG);
    let o = vili().arg("test").arg(d.join("modes")).output().unwrap();
    let (out, err) = text(&o);
    assert!(o.status.success(), "{out}{err}");
    assert!(out.contains("mode test true 7 true") && out.contains("1 passed, 0 failed"), "{out}");
    let o = vili().arg("run").arg(d.join("modes")).output().unwrap();
    let (out, err) = text(&o);
    assert!(o.status.success(), "{out}{err}");
    assert_eq!(out.trim(), "build false 7");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
#[cfg_attr(not(any(feature = "native", feature = "cranelift")), ignore = "builds executables: needs a code generator")]
fn run_forwards_arguments_and_exit_status() {
    let d = scratch("run");
    write(
        &d.join("main.odin"),
        "package main\n\nimport \"core:fmt\"\nimport \"core:os\"\n\nmain :: proc() {\n\tfmt.println(os.args[1:])\n\tos.exit(len(os.args))\n}\n",
    );
    let o = vili().arg("run").arg(d.join("main.odin")).args(["--", "a", "-b"]).output().unwrap();
    assert_eq!(text(&o).0, "[\"a\", \"-b\"]\n", "{}", text(&o).1);
    assert_eq!(o.status.code(), Some(3));
    let _ = std::fs::remove_dir_all(&d);
}

/// A fake Odin root whose library package has unreached declarations: one with a type
/// error, one with an unsupported feature. Subset mode (no `base:runtime`).
#[test]
fn check_all_checks_unreached_library_declarations() {
    let d = scratch("check-all");
    let root = d.join("root");
    std::fs::create_dir_all(root.join("base/runtime")).unwrap();
    write(
        &root.join("core/lib/lib.odin"),
        "package lib\n\nused :: proc() -> int { return 1 }\n\nunsupported :: proc() -> uintptr { return intrinsics.syscall(0) }\n\nimport \"base:intrinsics\"\n",
    );
    write(
        &d.join("app/main.odin"),
        "package main\n\nimport \"core:lib\"\n\nforeign import libc \"system:System\"\nforeign libc { exit :: proc \"c\" (code: i32) --- }\n\nmain :: proc() { exit(i32(lib.used())) }\n",
    );
    let check = |extra: &[&str]| vili().env("ODIN_ROOT", &root).arg("check").arg(d.join("app")).arg("--subset").args(extra).output().unwrap();
    let o = check(&[]);
    assert!(o.status.success(), "{}", text(&o).1);
    let o = check(&["--check-all"]);
    let err = text(&o).1;
    assert!(!o.status.success(), "unreached unsupported declaration not reported");
    assert!(err.contains("intrinsics.syscall is not supported") && err.contains("--check-all: 1 declaration(s)"), "{err}");
    write(&root.join("core/lib/bad.odin"), "package lib\n\nunused :: proc() { x: string = 5 }\n");
    assert!(check(&[]).status.success(), "unreached library declarations are not checked without --check-all");
    let err = text(&check(&["--check-all"])).1;
    assert!(err.contains("bad.odin(3:32)") && err.contains("Cannot convert '5' to 'string'"), "{err}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
#[cfg_attr(not(any(feature = "native", feature = "cranelift")), ignore = "builds executables: needs a code generator")]
fn odin_option_spellings() {
    let d = scratch("options");
    write(&d.join("main.odin"), "package main\n\nimport \"core:fmt\"\n\nmain :: proc() { fmt.println(\"ok\") }\n");
    let exe = d.join("out.exe");
    let o = vili()
        .arg("build")
        .arg(d.join("main.odin"))
        .args(["-file", "-o:speed", "-debug", "-build-mode:exe", "-target:darwin_arm64"])
        .arg(format!("-out:{}", exe.display()))
        .output()
        .unwrap();
    let err = text(&o).1;
    assert!(o.status.success(), "{err}");
    assert!(err.contains("-o:speed has no effect") && err.contains("-debug has no effect"), "{err}");
    assert_eq!(String::from_utf8_lossy(&Command::new(&exe).output().unwrap().stdout), "ok\n");
    for (flag, msg) in [
        ("-build-mode:dll", "not supported"),
        ("-target:linux_amd64", "not supported"),
        ("-no-such-option", "unknown or unsupported option"),
        ("--check-all", "apply to 'check' only"),
    ] {
        let o = vili().arg("build").arg(d.join("main.odin")).arg(flag).output().unwrap();
        assert_eq!(o.status.code(), Some(2), "{flag}");
        assert!(text(&o).1.contains(msg), "{flag}: {}", text(&o).1);
    }
    // `-vet` is accepted (Odin projects pass it in their build scripts) and says it does nothing.
    let o = vili().arg("check").arg(d.join("main.odin")).arg("-vet").output().unwrap();
    assert!(o.status.success() && text(&o).1.contains("-vet is not implemented"), "{}", text(&o).1);
    let o = vili().arg("--version").output().unwrap();
    assert!(text(&o).0.starts_with(&format!("vili {}", env!("CARGO_PKG_VERSION"))));
    let _ = std::fs::remove_dir_all(&d);
}

/// Globals boxed into `any` by their startup initializers keep the boxed value for the whole
/// program (M5.5: it pointed into the startup procedure's stack). Not in the differential
/// corpus: official dev-2026-12 crashes with a segmentation fault on this program.
#[test]
#[cfg_attr(not(any(feature = "native", feature = "cranelift")), ignore = "builds executables: needs a code generator")]
fn global_any_initializers_keep_their_values() {
    let d = scratch("global_any");
    write(
        &d.join("main.odin"),
        "package main\n\nimport \"core:fmt\"\n\nf :: proc \"contextless\" () -> int { return 41 }\n\
         g: any = f()\nh := []any{f(), \"x\"}\n\n\
         clobber :: proc() -> int {\n\ta: [256]int\n\tfor &x, i in a { x = i * 7 }\n\treturn a[255]\n}\n\n\
         main :: proc() {\n\t_ = clobber()\n\tfmt.println(g, h)\n}\n",
    );
    let o = vili().arg("run").arg(d.join("main.odin")).output().unwrap();
    assert_eq!(text(&o).0, "41 [41, \"x\"]\n", "{}", text(&o).1);
    let _ = std::fs::remove_dir_all(&d);
}

/// `foreign import "system:..."` libraries reach the linker (M5.5: they were dropped, so only
/// libSystem's symbols resolved; upstream test `test_paths_needed/darwin`): `libz.dylib` as
/// `-lz`, a framework as `-framework`, and `System` not at all.
#[test]
#[cfg_attr(not(any(feature = "native", feature = "cranelift")), ignore = "builds executables: needs a code generator")]
fn system_foreign_libraries_are_linked() {
    let d = scratch("system_libs");
    write(
        &d.join("main.odin"),
        "package main\n\nimport \"core:fmt\"\n\n\
         foreign import z \"system:libz.dylib\"\nforeign z { zlibVersion :: proc \"c\" () -> cstring --- }\n\n\
         foreign import cf \"system:CoreFoundation.framework\"\nforeign cf { CFAbsoluteTimeGetCurrent :: proc \"c\" () -> f64 --- }\n\n\
         foreign import libc \"system:System\"\nforeign libc { strlen :: proc \"c\" (s: cstring) -> uint --- }\n\n\
         @(require) foreign import unused \"system:libno_such_vili_library.dylib\"\n\n\
         main :: proc() {\n\tv := zlibVersion()\n\tfmt.println(v != nil && strlen(v) > 0, CFAbsoluteTimeGetCurrent() > 0)\n}\n",
    );
    // `@(require)` links a library no procedure uses (upstream: required imports are always
    // in the dependency set), so a missing one fails the link.
    let o = vili().arg("run").arg(d.join("main.odin")).output().unwrap();
    assert!(!o.status.success() && text(&o).1.contains("no_such_vili_library"), "{}", text(&o).1);
    let src = std::fs::read_to_string(d.join("main.odin")).unwrap().replace("@(require) ", "");
    write(&d.join("main.odin"), &src);
    let o = vili().arg("run").arg(d.join("main.odin")).output().unwrap();
    assert_eq!(text(&o).0, "true true\n", "{}", text(&o).1);
    assert_eq!(
        vili::system_link_args([
            "system:libz.dylib",
            "system:Cocoa.framework",
            "system:c",
            "system:m",
            "system:libz.dylib",
            "lib/foo.a",
            "system:dir/libx.dylib"
        ]),
        ["-lz", "-framework", "Cocoa", "-lm", "dir/libx.dylib"]
    );
    let _ = std::fs::remove_dir_all(&d);
}

/// `-disable-assert` (M5.5): `ODIN_DISABLE_ASSERT` is true, so `assert` (a runtime procedure
/// `@(disabled=ODIN_DISABLE_ASSERT)`) is not called and its arguments are not evaluated.
/// M5.5 hardening (R-76): `@(extra_linker_flags)` of a linked `foreign import` reaches the
/// linker (here the search path of a library built for the test); shell quoting is refused.
#[test]
#[cfg_attr(not(any(feature = "native", feature = "cranelift")), ignore = "builds executables: needs a code generator")]
fn extra_linker_flags_reach_the_linker() {
    let d = scratch("linker_flags");
    let lib = d.join("lib");
    write(&lib.join("seven.c"), "int vili_test_seven(void) { return 7; }\n");
    let cc = Command::new("clang").args(["-dynamiclib", "-o"]).arg(lib.join("libvilitestseven.dylib")).arg(lib.join("seven.c")).output().unwrap();
    assert!(cc.status.success(), "{}", text(&cc).1);
    let dir = lib.display().to_string();
    assert!(!dir.contains(char::is_whitespace), "scratch directory with spaces: {dir}");
    let program = |flags: &str| {
        format!(
            "package main\n\nimport \"core:fmt\"\n\n\
             @(extra_linker_flags=\"{flags}\")\nforeign import seven \"system:vilitestseven\"\n\
             foreign seven {{ vili_test_seven :: proc \"c\" () -> i32 --- }}\n\n\
             main :: proc() {{ fmt.println(vili_test_seven()) }}\n"
        )
    };
    write(&d.join("main.odin"), &program(&format!("-L{dir} -Wl,-rpath,{dir}")));
    let o = vili().arg("run").arg(d.join("main.odin")).output().unwrap();
    assert_eq!(text(&o).0, "7\n", "{}", text(&o).1);
    // Without the flags the library is not found.
    write(&d.join("main.odin"), &program(""));
    let o = vili().arg("run").arg(d.join("main.odin")).output().unwrap();
    assert!(!o.status.success() && text(&o).1.contains("vilitestseven"), "{}", text(&o).1);
    // Shell quoting: refused, not passed on.
    write(&d.join("main.odin"), &program("-L\\\"{dir}\\\""));
    let o = vili().arg("check").arg(d.join("main.odin")).output().unwrap();
    assert!(!o.status.success() && text(&o).1.contains("[unsupported]") && text(&o).1.contains("extra_linker_flags"), "{}", text(&o).1);
    let _ = std::fs::remove_dir_all(&d);
}

/// M5.5 final audit: `-out:` naming a source file replaced it with the executable. It is
/// refused, as by the official compiler ("would overwrite the input"), and the source is kept.
#[test]
#[cfg_attr(not(any(feature = "native", feature = "cranelift")), ignore = "builds executables: needs a code generator")]
fn output_never_overwrites_an_input() {
    let d = scratch("overwrite");
    let src = "package main\n\nimport \"core:fmt\"\n\nmain :: proc() { fmt.println(\"hi\") }\n";
    write(&d.join("a.odin"), src);
    write(&d.join("pkg/main.odin"), src);
    write(&d.join("pkg/other.odin"), "package main\n");
    for (cmd, input, out) in [
        ("build", d.join("a.odin"), d.join("a.odin")),
        ("run", d.join("a.odin"), d.join(".").join("a.odin")),
        ("build", d.join("pkg"), d.join("pkg/other.odin")),
    ] {
        let o = vili().arg(cmd).arg(&input).arg(format!("-out:{}", out.display())).output().unwrap();
        assert!(!o.status.success() && text(&o).1.contains("would overwrite the input"), "{cmd} {}: {}", out.display(), text(&o).1);
    }
    assert_eq!(std::fs::read_to_string(d.join("a.odin")).unwrap(), src);
    assert_eq!(std::fs::read_to_string(d.join("pkg/other.odin")).unwrap(), "package main\n");
    let _ = std::fs::remove_dir_all(&d);
}

/// M5.5 final audit: a relative `foreign import` path in an imported package was resolved
/// against the main input's directory, so the program failed to link, or linked a file of
/// the same name next to the main file. It names a file next to the declaring source file,
/// as upstream.
#[test]
#[cfg_attr(not(any(feature = "native", feature = "cranelift")), ignore = "builds executables: needs a code generator")]
fn foreign_paths_are_relative_to_the_declaring_file() {
    let d = scratch("foreign_rel");
    let archive = |dir: &Path, value: i32| {
        write(&dir.join("v.c"), &format!("int vili_value(void) {{ return {value}; }}\n"));
        let cc = Command::new("clang").arg("-c").arg(dir.join("v.c")).arg("-o").arg(dir.join("v.o")).output().unwrap();
        assert!(cc.status.success(), "{}", text(&cc).1);
        let ar = Command::new("ar").arg("rcs").arg(dir.join("lib.a")).arg(dir.join("v.o")).output().unwrap();
        assert!(ar.status.success(), "{}", text(&ar).1);
    };
    write(
        &d.join("app/sub/sub.odin"),
        "package sub\n\nforeign import lib \"lib.a\"\nforeign lib { vili_value :: proc \"c\" () -> i32 --- }\n\nget :: proc() -> i32 { return vili_value() }\n",
    );
    write(&d.join("app/main.odin"), "package main\n\nimport \"core:fmt\"\nimport \"sub\"\n\nmain :: proc() { fmt.println(sub.get()) }\n");
    archive(&d.join("app/sub"), 42);
    archive(&d.join("app"), 13); // a decoy next to the main file
    for input in [d.join("app"), d.join("app/main.odin")] {
        let o = vili().arg("run").arg(&input).output().unwrap();
        assert_eq!(text(&o).0, "42\n", "{}: {}", input.display(), text(&o).1);
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
#[cfg_attr(not(any(feature = "native", feature = "cranelift")), ignore = "builds executables: needs a code generator")]
fn disable_assert_skips_asserts() {
    let d = scratch("disable_assert");
    write(
        &d.join("main.odin"),
        "package main\n\nimport \"core:fmt\"\n\nside :: proc() -> bool { fmt.println(\"evaluated\"); return false }\n\n\
         main :: proc() {\n\tassert(side())\n\tfmt.println(ODIN_DISABLE_ASSERT)\n}\n",
    );
    let o = vili().arg("run").arg(d.join("main.odin")).arg("-disable-assert").output().unwrap();
    assert_eq!(text(&o).0, "true\n", "{}", text(&o).1);
    assert!(o.status.success());
    let o = vili().arg("run").arg(d.join("main.odin")).output().unwrap();
    assert!(text(&o).0.starts_with("evaluated\n"), "{:?}", text(&o));
    assert!(!o.status.success());
    let _ = std::fs::remove_dir_all(&d);
}

/// `-no-bounds-check` (M6.5): `ODIN_NO_BOUNDS_CHECK` is true and no index is checked, even
/// under `#bounds_check` (upstream `lb_bounds_check_disabled`). The unchecked read stays
/// inside the array behind the slice, so its value is defined.
#[test]
#[cfg_attr(not(any(feature = "native", feature = "cranelift")), ignore = "builds executables: needs a code generator")]
fn no_bounds_check_disables_checks() {
    let d = scratch("no_bounds_check");
    write(
        &d.join("main.odin"),
        "package main\n\nimport \"core:fmt\"\n\nb := [4]int{1, 2, 3, 4}\n\n\
         main :: proc() {\n\ts := b[:2]\n\ti := 3\n\tfmt.println(ODIN_NO_BOUNDS_CHECK)\n\t#bounds_check { fmt.println(s[i]) }\n}\n",
    );
    let o = vili().arg("run").arg(d.join("main.odin")).arg("-no-bounds-check").output().unwrap();
    assert_eq!(text(&o).0, "true\n4\n", "{}", text(&o).1);
    assert!(o.status.success());
    let o = vili().arg("run").arg(d.join("main.odin")).output().unwrap();
    let (out, err) = text(&o);
    assert_eq!(out, "false\n");
    assert!(err.contains("Bounds check failed: 3 is out of range 0..<2"), "{err}");
    assert!(!o.status.success());
    let _ = std::fs::remove_dir_all(&d);
}

/// M7 audit: named `soa_zip` arguments in another order than the hint's fields must not take
/// the hint's type (the columns would sit under the wrong fields). Official Odin's checker
/// accepts this program and its backend then fails an assertion; Vili rejects it.
#[test]
fn soa_zip_hint_needs_field_order() {
    let dir = scratch("soa_zip_order");
    let main = dir.join("main.odin");
    write(
        &main,
        "package main\nS :: struct { b: f32, a: int }\nmain :: proc() {\n\tints := []int{1, 2, 3}\n\tfls := []f32{0.5, 1.5, 2.5}\n\ts: #soa[]S = soa_zip(a = ints, b = fls)\n\t_ = s\n}\n",
    );
    let o = vili().args(["check", main.to_str().unwrap()]).output().unwrap();
    let (_, err) = text(&o);
    assert!(!o.status.success(), "accepted: {err}");
    assert!(err.contains("main.odin(6:"), "unexpected diagnostic: {err}");
    let ordered = dir.join("ordered.odin");
    write(
        &ordered,
        "package main\nS :: struct { a: int, b: f32 }\nmain :: proc() {\n\tints := []int{1, 2, 3}\n\tfls := []f32{0.5, 1.5, 2.5}\n\ts: #soa[]S = soa_zip(a = ints, b = fls)\n\t_ = s\n}\n",
    );
    let o = vili().args(["check", ordered.to_str().unwrap()]).output().unwrap();
    assert!(o.status.success(), "rejected: {}", text(&o).1);
}

/// `for e in s` over a bit_set backed by an array of integers (M7.5). The official compiler
/// dev-2026-12 fails on these loops (an LLVM constant assertion, or `lb_emit_conv` "Not
/// Identical"), so the difference test cannot cover them: each loop is checked here against
/// `in`, which is compared with the official compiler by tests/odin/runtime/220_m75_bit_set_wide.
/// The members must come in ascending order, each once, with `break` and `continue` honoured.
#[test]
#[cfg_attr(not(any(feature = "native", feature = "cranelift")), ignore = "builds executables: needs a code generator")]
fn for_in_array_backed_bit_set_matches_membership() {
    let d = scratch("for_in_bit_set_array");
    write(
        &d.join("main.odin"),
        r#"package main

import "core:fmt"

Big :: enum { V0 = 0, V5 = 5, V64 = 64, V127 = 127, V128 = 128, V200 = 200, V255 = 255 }
Small :: enum u8 { A, B, C, D, E, F, G, H, I, J, K }

check :: proc(s: $S, $E: typeid) -> bool {
	got: [dynamic]E
	defer delete(got)
	for e in s {
		append(&got, e)
	}
	want: [dynamic]E
	defer delete(want)
	for e in E {
		if e in s {
			append(&want, e)
		}
	}
	if len(got) != len(want) {
		return false
	}
	for g, i in got {
		if g != want[i] {
			return false
		}
	}
	return true
}

main :: proc() {
	n := 3
	ok := true
	ok &= check(bit_set[Big; [4]u64]{.V0, .V64, .V127, .V128, .V255}, Big)
	ok &= check(bit_set[Big; [4]u64]{}, Big)
	ok &= check(~bit_set[Big; [4]u64]{.V5}, Big)
	ok &= check(bit_set[Small; [3]u8]{.A, Small(n), .K}, Small)
	ok &= check(bit_set[Small; [2]u32]{.B, .J, .K}, Small)
	ok &= check(bit_set[Small; [2]u64]{.A, .K}, Small)
	ok &= check(bit_set[Small; [1]u16]{.C, .H}, Small)
	seen := 0
	walk := bit_set[Big; [4]u64]{.V0, .V5, .V64, .V200, .V255}
	for e in walk {
		if e == .V5 {
			continue
		}
		if e == .V200 {
			break
		}
		seen += int(e)
	}
	fmt.println(ok, seen)
}
"#,
    );
    let o = vili().arg("run").arg(d.join("main.odin")).output().unwrap();
    assert_eq!(text(&o).0, "true 64\n", "{}", text(&o).1);
    assert!(o.status.success());
    let _ = std::fs::remove_dir_all(&d);
}

/// M7.5: the runner's per-test behaviour, as upstream's (`odin test` gives the same four
/// failures for this package): a panic or trap fails only its test; `expect_assert`,
/// `expect_signal` and `expect_leaks` work; leaks are reported (failures only with
/// `ODIN_TEST_FAIL_ON_BAD_MEMORY`); `ODIN_TEST_NAMES` and `ODIN_TEST_RANDOM_SEED` apply.
const RUNNER_PKG: &str = r#"package runner

import "base:intrinsics"
import "core:fmt"
import "core:mem"
import "core:testing"

@(test)
t_ok :: proc(t: ^testing.T) {
	fmt.println("seed", t.seed)
	testing.expect(t, true)
}

@(test)
t_fail :: proc(t: ^testing.T) {
	testing.expect(t, false, "meant to fail")
}

@(test)
t_panic :: proc(t: ^testing.T) {
	panic("boom")
}

@(test)
t_bounds :: proc(t: ^testing.T) {
	a := []int{1}
	i := 5
	fmt.println(a[i])
}

@(test)
t_expect_assert :: proc(t: ^testing.T) {
	testing.expect_assert(t, "expected boom")
	panic("expected boom")
}

@(test)
t_expect_signal :: proc(t: ^testing.T) {
	testing.expect_signal(t, 5) // SIGTRAP
	intrinsics.trap()
}

@(test)
t_expect_missing :: proc(t: ^testing.T) {
	testing.expect_assert(t, "never")
}

@(test)
t_leak :: proc(t: ^testing.T) {
	p := new(int)
	p^ = 1
}

@(test)
t_expect_leaks :: proc(t: ^testing.T) {
	testing.expect_leaks(t, proc(t: ^testing.T) {
		_ = new(int)
		_ = new(i64)
	}, proc(t: ^testing.T, ta: ^mem.Tracking_Allocator) {
		testing.expect_value(t, len(ta.allocation_map), 2)
	})
}

@(test)
t_after :: proc(t: ^testing.T) {
	fmt.println("still running")
}

// Tests in file-scope `when` branches (M7.5: not found before; tests/core/crypto).
when !testing.INLINE {
	@(test)
	t_in_when :: proc(t: ^testing.T) {
		fmt.println("in when")
	}
} else {
	@(test)
	t_in_else :: proc(t: ^testing.T) {
		testing.fail(t)
	}
}
"#;

#[test]
#[cfg_attr(not(any(feature = "native", feature = "cranelift")), ignore = "builds executables: needs a code generator")]
fn test_runner_isolates_tests_and_tracks_memory() {
    let d = scratch("runner");
    write(&d.join("runner/runner.odin"), RUNNER_PKG);
    let o = vili().arg("test").arg(d.join("runner")).arg("-define:ODIN_TEST_RANDOM_SEED=42").output().unwrap();
    let (out, err) = text(&o);
    assert_eq!(o.status.code(), Some(1), "{out}{err}");
    for (name, ok) in [
        ("t_ok", true),
        ("t_fail", false),
        ("t_panic", false),
        ("t_bounds", false),
        ("t_expect_assert", true),
        ("t_expect_signal", true),
        ("t_expect_missing", false),
        ("t_leak", true),
        ("t_expect_leaks", true),
        ("t_after", true),
        ("t_in_when", true),
    ] {
        let line = format!("runner.{name} ... {}", if ok { "ok" } else { "FAILED" });
        assert!(out.contains(&line), "{line}\n{out}{err}");
    }
    assert!(out.contains("seed 42") && out.contains("still running") && out.contains("7 passed, 4 failed"), "{out}");
    assert!(out.contains("running 11 test(s)") && out.contains("in when") && !out.contains("t_in_else"), "{out}");
    assert!(err.contains("panic: boom") && err.contains("returned without the assertion or signal it expected"), "{err}");
    assert!(err.contains("[Warning] memory of `runner.t_leak`: 1 leak(s)") && err.contains("runner.odin:50:t_leak()"), "{err}");
    // Leaks fail the test with ODIN_TEST_FAIL_ON_BAD_MEMORY; ODIN_TEST_NAMES selects tests.
    let o = vili()
        .arg("test")
        .arg(d.join("runner"))
        .arg("-define:ODIN_TEST_FAIL_ON_BAD_MEMORY=true")
        .arg("-define:ODIN_TEST_NAMES=runner.t_leak,t_ok")
        .output()
        .unwrap();
    let (out, err) = text(&o);
    assert_eq!(o.status.code(), Some(1), "{out}{err}");
    assert!(out.contains("running 2 test(s)") && out.contains("runner.t_leak ... FAILED") && out.contains("1 passed, 1 failed"), "{out}");
    let o = vili().arg("test").arg(d.join("runner")).arg("-define:ODIN_TEST_NAMES=nope").output().unwrap();
    assert_eq!(o.status.code(), Some(1));
    let _ = std::fs::remove_dir_all(&d);
}
