# Vili 0.1.0-alpha.3 release notes

Vili is an independent compiler for the Odin programming language, written in Rust. It is not affiliated with the Odin project. This is its third alpha release. It is for trying Vili on your own code and reporting what breaks. It is not ready for production use, and it is not fully compatible with Odin.

This release contains two milestones, M7 and M7.5. The full list is in [CHANGELOG.md](https://github.com/Belligerently/vili/blob/v0.1.0-alpha.3/CHANGELOG.md). The evidence is in the milestone reports:
- [M7 report](https://github.com/Belligerently/vili/blob/v0.1.0-alpha.3/m7/report/M7-report.md);
- [M7.5 report](https://github.com/Belligerently/vili/blob/v0.1.0-alpha.3/m7.5/report/M7.5-report.md).

## What is new since 0.1.0-alpha.2

- **Real projects build.** Two of the four pinned real-world projects now build unmodified and pass functional checks against the official compiler's builds:
  - [ols](https://github.com/DanielGavin/ols), the Odin language server: all 1081 of its tests pass with leak checking enforced, and it gives identical responses to the official build's in scripted LSP sessions;
  - four of [odin-http](https://github.com/laytan/odin-http)'s examples (`minimal`, `complete`, `readme`, `routing`), which give identical HTTP responses.

  markdown-preview's six test packages pass, but the app itself needs Objective-C. karl2d does not build: it needs matrices, then Objective-C.
- **Much more of the language.** Added:
  - atomics;
  - `[dynamic; N]T`;
  - dynamic array and map literals;
  - `bit_field`;
  - most `#soa` forms, including `#soa` pointers;
  - array arithmetic and swizzles;
  - `#load`, `#exists`, `#load_directory` and `#location`;
  - complex and quaternion arithmetic;
  - bit_sets wider than 64 bits;
  - all 71 `simd_*` intrinsics, using NEON instructions for 16-byte vectors where one fits;
  - `#simd` values in C calls;
  - the AArch64 intrinsics that `core:simd/arm`, `core:hash` and `core:crypto` use.
- **Much more of `core`.** A whole-package check now passes for 235 of the 272 `core` directories, against 74 at alpha.2. These include `sync`, `thread`, `net`, `nbio`, `encoding/json`, `simd` and all 65 `crypto` packages. 23 directories stop at a named unsupported feature, and the other 14 fail with the official compiler too.
- **`vili test` behaves more like `odin test`.** Each test runs in its own process, so a panic or a failed `fail_now` fails that test and the run continues. Upstream's tracking allocator reports leaks and bad frees. `ODIN_TEST_NAMES`, `ODIN_TEST_RANDOM_SEED` and `ODIN_TEST_LOG_LEVEL` work. KNOWN-LIMITATIONS lists the remaining differences: no thread pool and no timeouts.
- **More missing diagnostics added.** Among them:
  - use of `@(private)` and `#+private` declarations from another package;
  - names promoted twice by `using` fields;
  - type assertions on constants;
  - compiler limits on deep nesting and huge constants, which now give upstream's error instead of a crash.

## Correctness fixes

M7 and M7.5 found and fixed 15 silent miscompilations, where Vili built a program that behaved differently from the official compiler's build:
- **Ten are in code older than M7, so alpha.2 could miscompile the programs they affect.** Seven were found in M7. Three were found in M7.5:
  - assignments evaluated the right-hand side before the target's address, where Odin evaluates the address first (present since M3);
  - float `simd_reduce_min` and `simd_reduce_max` mishandled NaN lanes and signed zeros;
  - file-private `@(init)` procedures of library packages never ran.
- **The other five were in code written during M7 and never released.**

They were found by building ols and the standard library, by running upstream's test suites, and by the two final audits. Each has a regression test. Also fixed:
- internal compiler errors, such as on constants of union types;
- wrong rejections of valid code.

The CHANGELOG lists each fix.

## What this release is

- **Platform:** one binary for arm64 macOS (Apple Silicon), macOS 11 or later. Linking needs Apple's Command Line Tools (`xcode-select --install`). See [INSTALL.md](https://github.com/Belligerently/vili/blob/v0.1.0-alpha.3/docs/release/INSTALL.md).
- **Code generation:** Vili's own AArch64 backend. There is no LLVM or Cranelift code generator in the release binary. Vili writes Mach-O objects itself and links them with Apple's `ld` through `clang`.
- **Libraries:** the archive includes the `base` and `core` libraries of official Odin `dev-2026-12` (commit `709b1cf`), unmodified. Vili compiles them from source. This pinned release is also Vili's reference for behaviour.
- **Commands:** `vili build`, `run`, `check` and `test`, with Odin's option spellings where Vili supports them (`-out:`, `-collection:`, `-define:`, `-disable-assert`, `-no-bounds-check`, `-no-entry-point`, ...). Run `vili --help`.

## What does not work yet

Vili refuses anything it does not implement with an `[unsupported]` diagnostic that names the feature. It never compiles such code on a best-effort basis. The largest gaps:
- Objective-C, which rules out the macOS framework packages (`core:sys/darwin/Foundation` and others) and apps that use them;
- matrices, which rules out `core:math/linalg`;
- inline `asm` and system calls;
- the `using` statement;
- imaginary literals (`2i`);
- `simd_*` arithmetic on `f16` lanes;
- 16-byte atomics;
- procedures as constant polymorphic parameters;
- build modes other than executables.

Other limitations:
- Vili reports only the first error of a run.
- It generates no debug information.
- It has one code quality level: no inlining, no global optimization, no optimizing mode (`-o:speed` warns).
- Compilation is single-threaded and not incremental.

[KNOWN-LIMITATIONS.md](https://github.com/Belligerently/vili/blob/v0.1.0-alpha.3/docs/release/KNOWN-LIMITATIONS.md) lists these and the known wrong rejections, missing diagnostics and behaviour differences. [COMPATIBILITY.md](https://github.com/Belligerently/vili/blob/v0.1.0-alpha.3/docs/release/COMPATIBILITY.md) has the measured results.

## How it is checked

Vili is checked against the official compiler, comparing program output and diagnostics:
- its test corpus of 743 programs;
- randomly generated programs, valid and invalid;
- a randomized C calling-convention matrix;
- random intermediate code, against Vili's own interpreter;
- upstream's `tests/core`, `tests/issues` and `tests/internal`, with the four projects' targets: 156 of 375 targets agree with official (123 at M7, 75 at alpha.2), with no wrong rejections, internal errors or test-count differences; 2 missing diagnostics; 108 stop at an unsupported feature or option, and official rejects 109;
- the four real projects.

A time-limited final audit (30 minutes, AI-assisted, internal; not an independent or human review) sampled the riskiest M7.5 changes. It found:
- one silent miscompilation, the float reductions above, present since alpha.2;
- one internal error and four other defects, all fixed with regression tests;
- six minor issues, recorded in KNOWN-LIMITATIONS or in the audit record.

The record is [m7.5/report/M7.5-AUDIT.md](https://github.com/Belligerently/vili/blob/v0.1.0-alpha.3/m7.5/report/M7.5-AUDIT.md).

No known miscompilation remains. That does not mean there are none. A wrong-code bug (a miscompilation) is the most serious kind of bug for Vili; please report it (see [SECURITY.md](https://github.com/Belligerently/vili/blob/v0.1.0-alpha.3/SECURITY.md)).

## Performance

Measured on one MacBook Air (M2, 8 GB) on 2026-12-20. Medians of 10 runs:

| | Official `-o:none` | Official `-o:minimal` | Vili |
|---|---:|---:|---:|
| ols: build wall time | 1043 ms | 1038 ms | 357 ms |
| ols: compiler peak memory | 666 MiB | 695 MiB | 135 MiB |
| odin-http `minimal`: build wall time | 339 ms | 317 ms | 148 ms |
| odin-http: compiler peak memory | 365 MiB | 363 MiB | 55 MiB |

On the 12 benchmark programs, Vili's generated code runs:
- 0.23–0.93× as long as official `-o:none` code;
- 0.55–1.17× as long as official `-o:minimal` code. It is slower only on the map-heavy RS1.

It retires more instructions than `-o:minimal` code on 4 of the 12.

Vili compiles less of the language than the official compiler, has no optimizing mode and generates no debug information, so the two compilers do not do equal work. **The measurements are not a claim that Vili is faster than the official compiler in general.** The method and raw data are in [docs/BENCHMARKS.md](https://github.com/Belligerently/vili/blob/v0.1.0-alpha.3/docs/BENCHMARKS.md) and the M7.5 report.

## How Vili is developed

Vili is developed with substantial AI assistance: almost all of its code, tests and documentation were written by Anthropic's Claude, through Claude Code, working from the maintainer's milestone briefs. **There has been no systematic line-by-line human review of the code, and no independent external review.** Correctness rests on the automated checks above and on reproducible evidence. The README's "Development with AI assistance" section gives the details, and independent review is welcome.

## Licence

Vili is licensed under the Apache License, Version 2.0 (`LICENSE`, `NOTICE`). Other components keep their own licences:
- the included Odin libraries: zlib, plus the licence files inside `lib/vili/odin`;
- the Rust crates compiled into `vili`: see `THIRD-PARTY-NOTICES.txt`, which also lists what programs built by Vili contain.

## Reporting problems

See [CONTRIBUTING.md](https://github.com/Belligerently/vili/blob/v0.1.0-alpha.3/CONTRIBUTING.md). Include:
- `vili version`;
- the smallest program that shows the problem;
- what the official Odin `dev-2026-12` compiler does with it.
