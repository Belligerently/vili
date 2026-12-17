# Security policy

Vili is alpha software. It has not been audited for security or hardened. Do not use it in security-sensitive settings, or to compile untrusted source code you would not run yourself.

## Reporting a problem

Report suspected vulnerabilities privately through GitHub's private vulnerability reporting: on the repository's **Security** tab, choose **Report a vulnerability**. Do not open a public issue. Include the input that triggers the problem, the command used, and the observed and expected behaviour.

Only the latest release and the `main` branch are supported.

## What counts as a security issue

- **Compiler crashes or hangs on any input.** The frontend has documented nesting and size limits; going past them must produce a diagnostic, not a crash.
- **Miscompilation.** An executable that Vili built behaves differently from the official Odin compiler's `-o:none` build of the same program. Silent wrong code is treated as a correctness bug of the highest priority, above crashes.
- **Memory-safety bugs in the compiler.** These should not occur:
  - Vili is written in safe Rust. `unsafe` is denied workspace-wide.
  - The only exceptions are a few documented calls into the macOS C library in `crates/vili/src/sys.rs` and, in the `difftest` test harness (not part of releases), a counting allocator and the coverage callbacks of the coverage-guided fuzzer.

## Scope notes

- `vili build`, `run` and `test` run `clang`, which runs Apple `ld`, to link executables. Apart from that, Vili runs only the executable it has just built (`vili run`, `vili test`), and it downloads nothing.
- Vili reads the source files of the package being compiled and of the packages it imports. It writes the executable where `-out:` says (by default, in the current directory), and an object file in `$TMPDIR` that it removes after linking. `vili run` and `vili test` without `-out:` also put the executable in `$TMPDIR` and remove it.
- Executables built by Vili include the official Odin `base:runtime` and the library packages they import, compiled unmodified, with bounds checks enabled. `-no-bounds-check` and `#no_bounds_check` are ignored: bounds checks stay on.
- Release archives are built reproducibly by `release/build.sh`, which writes SHA-256 checksums for them. They are not notarized by Apple.
