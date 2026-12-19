# Vili 0.1.0-alpha.2 release notes

Vili is an independent compiler for the Odin programming language, written in Rust. It is not affiliated with the Odin project. This is its second alpha release. It is for trying Vili on your own code and reporting what breaks. It is not ready for production use.

## What is new since 0.1.0-alpha.1

The full list is in `CHANGELOG.md`; the measurements are in the milestone reports M6 and M6.5 (`m6/report/M6-report.md`, `m6.5/report/M6.5-report.md` in the repository).

- **Faster generated code.** The native backend now runs a block-local cleanup before code generation (forwarding, folding, removal of aggregate copies and dead code), shares registers and stack slots between locals whose lifetimes do not overlap, and lays out failure paths out of the way. On the benchmark programs, generated code runs 0.23–0.93× as long as official `-o:none` code; at alpha.1 it ran 1.05–1.63× as long on the standard-library programs.
- **Smaller executables.** `__text` is about 35% smaller than at alpha.1 on the benchmark programs (47% on the map-heavy one).
- **Compile speed kept.** The compiler retires 3.7–6.6% fewer instructions than alpha.1 on the benchmark programs (link excluded), and whole builds take the same wall time.
- **`#no_bounds_check`, `#bounds_check` and `-no-bounds-check` work.** alpha.1 accepted them and kept every bounds check. The `base` and `core` libraries use `#no_bounds_check` themselves, so library code now runs without the checks official Odin also omits there.
- **Robustness.** Procedures larger than about 1 MiB of machine code compile (branch relaxation); stack frames over 4 KiB are probed; calls with very many stack arguments work.

## What this release is

- **Platform:** one binary for arm64 macOS (Apple Silicon), macOS 11 or later. Linking needs Apple's Command Line Tools (`xcode-select --install`). See [INSTALL.md](INSTALL.md).
- **Code generation:** Vili's own AArch64 backend. There is no LLVM or Cranelift code generator in the release binary. Vili writes Mach-O objects itself and links them with Apple's `ld` through `clang`.
- **Libraries:** the archive includes the `base` and `core` libraries of official Odin `dev-2026-12` (commit `709b1cf`), unmodified. Vili compiles them from source. This pinned release is also Vili's reference for behaviour.
- **Commands:** `vili build`, `run`, `check` and `test`, with Odin's option spellings where Vili supports them (`-out:`, `-collection:`, `-define:`, `-disable-assert`, `-no-bounds-check`, `-no-entry-point`, ...). Run `vili --help`.

## What works

- Most of the core language. That includes structs, unions, enums, bit_sets, slices, dynamic arrays, maps, `any`, type information and reflection, parametric polymorphism with `where` clauses, procedure groups, `defer`, `or_return`, `when` and `#config`.
- Programs using the common parts of `core:fmt`, `strings`, `strconv`, `math`, `os`, `time`, `mem` and `slice`.
- `vili test` runs a package's `@(test)` procedures on the unmodified `core:testing`. As under `odin test`, `ODIN_TEST` is `true`.
- `foreign import` of `system:` libraries, frameworks and object files, with `@(require)` and `@(extra_linker_flags=...)`.

[COMPATIBILITY.md](COMPATIBILITY.md) has the measured results.

## What does not work yet

Vili refuses anything it does not implement with an `[unsupported]` diagnostic that names the feature. It never compiles such code on a best-effort basis. The largest gaps are unchanged since alpha.1:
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
- It has one code quality level: no inlining, no global optimization, no optimizing mode (`-o:speed` warns).
- Compilation is single-threaded and not incremental.

Known wrong rejections of valid code are listed in [KNOWN-LIMITATIONS.md](KNOWN-LIMITATIONS.md).

## Correctness

Vili is checked against the official compiler, comparing program output:
- on its test corpus (461 programs);
- on randomly generated programs;
- on a randomized C calling-convention matrix;
- on random intermediate code, against Vili's own interpreter;
- on upstream's `tests/core` and `tests/issues`.

The register and stack-slot sharing added in this release is also tested with sharing forced in every function. The final audit for this release found one miscompile in that new code, under register pressure, before release; it was fixed and has a regression test. No known miscompile remains. That does not guarantee there are none. A wrong-code bug (a miscompilation) is the most serious kind of bug for Vili; please report it (see [SECURITY.md](../../SECURITY.md)).

## Performance

[docs/BENCHMARKS.md](https://github.com/Belligerently/vili/blob/main/docs/BENCHMARKS.md) and the [M6.5 report](https://github.com/Belligerently/vili/blob/main/m6.5/report/M6.5-report.md) give the measurements and methods for compile times, memory and generated-code speed on one MacBook Air (M2, 8 GB), against official Odin and Apple Clang. Vili compiles less of the language than the official compiler, has no optimizing mode and generates no debug information, so the two compilers do not do equal work. Official `-o:minimal` generates faster code than Vili on one of the twelve benchmark programs (the map-heavy one), and Apple Clang `-O1` on 7 of the 9 paired C/Odin kernels. **The measurements are not a claim that Vili is faster than the official compiler in general.**

## Licence

Vili is licensed under the Apache License, Version 2.0 (`LICENSE`, `NOTICE`). The included Odin libraries keep their own licences (zlib, and the licence files inside `lib/vili/odin`), and the Rust crates compiled into `vili` keep theirs (`THIRD-PARTY-NOTICES.txt`, which also lists what programs built by Vili contain).

## Reporting problems

See [CONTRIBUTING.md](../../CONTRIBUTING.md). Include:
- `vili version`;
- the smallest program that shows the problem;
- what the official Odin `dev-2026-12` compiler does with it.
