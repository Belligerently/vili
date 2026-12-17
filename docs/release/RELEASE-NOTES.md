# Vili 0.1.0-alpha.1 release notes

Vili is an independent compiler for the Odin programming language, written in Rust. It is not affiliated with the Odin project. This is its first alpha release. It is for trying Vili on your own code and reporting what breaks. It is not ready for production use.

## What this release is

- **Platform:** one binary for arm64 macOS (Apple Silicon), macOS 11 or later. Linking needs Apple's Command Line Tools (`xcode-select --install`). See [INSTALL.md](INSTALL.md).
- **Code generation:** Vili's own AArch64 backend. There is no LLVM or Cranelift code generator in the release binary. Vili writes Mach-O objects itself and links them with Apple's `ld` through `clang`.
- **Libraries:** the archive includes the `base` and `core` libraries of official Odin `dev-2026-12` (commit `709b1cf`), unmodified. Vili compiles them from source. This pinned release is also Vili's reference for behaviour.
- **Commands:** `vili build`, `run`, `check` and `test`, with Odin's option spellings where Vili supports them (`-out:`, `-collection:`, `-define:`, `-disable-assert`, `-no-entry-point`, ...). Run `vili --help`.

## What works

- Most of the core language. That includes structs, unions, enums, bit_sets, slices, dynamic arrays, maps, `any`, type information and reflection, parametric polymorphism with `where` clauses, procedure groups, `defer`, `or_return`, `when` and `#config`.
- Programs using the common parts of `core:fmt`, `strings`, `strconv`, `math`, `os`, `time`, `mem` and `slice`.
- `vili test` runs a package's `@(test)` procedures on the unmodified `core:testing`. As under `odin test`, `ODIN_TEST` is `true`.
- `foreign import` of `system:` libraries, frameworks and object files, with `@(require)` and `@(extra_linker_flags=...)`.

[COMPATIBILITY.md](COMPATIBILITY.md) has the measured results.

## What does not work yet

Vili refuses anything it does not implement with an `[unsupported]` diagnostic that names the feature. It never compiles such code on a best-effort basis. The largest gaps are:
- atomics, which rules out `core:sync`, `core:thread` and `core:crypto`;
- `[dynamic; N]T`, which rules out `core:nbio` and the network packages;
- `#load` and `#exists`;
- `bit_field`, `#soa`, matrices and most SIMD;
- Objective-C;
- inline `asm`;
- compound literals of dynamic arrays and maps.

As a result, none of the four real projects evaluated (ols, karl2d, odin-http, markdown-preview) builds completely yet.

Other limitations:
- Vili reports only the first error of a run.
- It generates no debug information.
- It does not optimize.

Known wrong rejections of valid code are listed in [KNOWN-LIMITATIONS.md](KNOWN-LIMITATIONS.md).

## Correctness

Vili is checked against the official compiler, comparing program output:
- on its test corpus;
- on randomly generated programs;
- on a randomized C calling-convention matrix;
- on upstream's `tests/core` and `tests/issues`.

The M5.5 evaluation found one such program (`@(disabled)` procedures still ran) and it was fixed. After that fix, and after the final hardening pass, no evaluation for this release found a program that Vili built and that then behaved differently from the official build. That does not guarantee there are none. A wrong-code bug (a miscompilation) is the most serious kind of bug for Vili; please report it (see [SECURITY.md](../../SECURITY.md)).

## Performance

The [M5.5 complete report](https://github.com/Belligerently/vili/blob/main/m5.5/report/M5.5-COMPLETE-REPORT.md) and [docs/BENCHMARKS.md](https://github.com/Belligerently/vili/blob/main/docs/BENCHMARKS.md) give the measurements and methods for compile times, memory and generated-code speed on one MacBook Air (M2, 8 GB). Vili compiles less of the language than the official compiler, does not optimize and generates no debug information, so the two compilers do not do equal work. **The measurements are not a claim that Vili is faster than the official compiler in general.**

## Licence

Vili is licensed under the Apache License, Version 2.0 (`LICENSE`, `NOTICE`). The included Odin libraries keep their own licences (zlib, and the licence files inside `lib/vili/odin`), and the Rust crates compiled into `vili` keep theirs (`THIRD-PARTY-NOTICES.txt`, which also lists what programs built by Vili contain).

## Reporting problems

See [CONTRIBUTING.md](../../CONTRIBUTING.md). Include:
- `vili version`;
- the smallest program that shows the problem;
- what the official Odin `dev-2026-12` compiler does with it.
