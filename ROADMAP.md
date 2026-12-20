# Vili roadmap

Vili is developed in milestones. Each milestone ends with a written report and reproducible evidence, and the next one starts only after explicit approval. Scope and order may change based on what each milestone measures. No release dates are planned.

| Milestone | Objective | Status |
|---|---|---|
| M0 | Reference benchmarking | Complete |
| M1 | Minimal working compiler | Complete |
| M2 | Original native backend | Complete |
| M3A | Frontend architecture and targeted improvements | Complete |
| M3B | Type system, memory operations and aggregate ABI | Complete |
| M4 | Runtime compatibility | Complete (accepted 2026-12-15) |
| M5 | Standard library compatibility and alpha feature completion | Complete (accepted 2026-12-16) |
| M5.5 | Stabilization, release preparation and final audit | Complete (accepted 2026-12-16) |
| v0.1.0-alpha.1 | First public alpha release | Released 2026-12-16 |
| M6 | Native backend optimization and comparative performance | Complete (accepted 2026-12-19) |
| M6.5 | Compile latency and code generation follow-up | Complete (2026-12-19) |
| v0.1.0-alpha.2 | Second public alpha release | Released 2026-12-19 |
| M7 | Real-world Odin compatibility | Complete (2026-12-20) |
| M7.5 | Compatibility hardening, SIMD and engineering assurance | Complete (2026-12-20) |
| v0.1.0-alpha.3 | Third public alpha release | Released 2026-12-20 |
| — | Incremental compilation (planned as M7 before M7 was redirected; not yet scheduled) | Planned |
| M8 | Expanded language compatibility | Planned |
| M9 | Optimized release builds | Planned |
| M10 | Additional platforms and architectures | Planned |

**Feature freeze.** M5 ends with a feature freeze. Until the first alpha, new functionality is
added only when it resolves a release-blocking compatibility issue.

**Standing rules for every milestone:**
- Apple Silicon macOS is the only target until M10.
- No milestone closes with a known miscompilation.
- Every supported feature is tested differentially against the pinned official Odin compiler.
- Performance claims require recorded, reproducible measurements.

## Completed

### M0 — Reference benchmarking
Measured the official Odin compiler (`dev-2026-12`, `709b1cf`) on this machine:
- per-phase build times, LLVM's share of the build, and link time;
- peak memory and thread scaling;
- rebuild behaviour.

No Vili code was involved. Report: [m0/report/](m0/report).

### M1 — Minimal working compiler
An end-to-end pipeline for a scalar Odin subset:
- lexer, parser, checker and lowering to OIR;
- the OIR verifier and interpreter;
- the temporary Cranelift backend;
- Mach-O output and linking through Apple `ld`.

M1 also produced the differential test harness. Report: [m1/report/M1-report.md](m1/report/M1-report.md).

### M2 — Original native backend
An original AArch64 backend (`codegen_native`) that turns verified OIR into Mach-O objects without LLVM, Cranelift or an external assembler:
- its own instruction encoder, validated against `llvm-mc` and `clang`;
- single-pass register allocation;
- the Apple arm64 calling convention and compact unwind information.

Testing covered differential, ABI, OIR-level and fuzz tests, plus benchmarks against Cranelift and the official compiler. Report: [m2/report/M2-GateB-report.md](m2/report/M2-GateB-report.md). Its recommendation was accepted at Gate B: the native backend is the intended long-term default for development builds, and Cranelift is kept as an independent reference until native reaches feature parity.

### M3A — Frontend architecture and targeted improvements
Arena syntax trees, interned type identifiers, separate resolution/checking/constant passes,
compact side tables and a more compact OIR. Report: [m3/report/M3A-report.md](m3/report/M3A-report.md).

### M3B — Type system, memory operations and aggregate ABI
Structs, arrays, slices, strings, pointers, enums, unions, `distinct`, `bit_set`, procedure
groups, multiple results, `defer`, the Odin calling convention and the arm64 C ABI for
aggregates. Report: [m3/report/M3-report.md](m3/report/M3-report.md).

### M4 — Runtime compatibility
The official `base:runtime` compiled unmodified by the native backend, with real startup and
context: type information, maps, dynamic arrays, `any`, `when`, `#config`, init order and
thread-local storage. Subset mode is kept for the scalar benchmarks. Report:
[m4/report/M4-report.md](m4/report/M4-report.md).

### M5 — Standard library compatibility and alpha feature completion
Unmodified `core:fmt` programs and practical programs using `core:strings`, `core:os`,
`core:mem`, `core:strconv` and other packages; parametric polymorphism, `where`, polymorphic
aggregates, variadics, enumerated arrays and reflection; the first standard-library-inclusive
benchmarks; a 30-minute pre-alpha audit and the M5.5 backlog. Reports:
[m5/report/M5-report.md](m5/report/M5-report.md), [m5/report/M5-AUDIT.md](m5/report/M5-AUDIT.md).

### M5.5 — Stabilization and release preparation
Every verified defect from the M5 audit fixed with a regression test; the standard library's
62 wrong rejections resolved; parser coverage of the upstream tree; `vili test`,
`-collection`, `-define` and `--check-all`; packaging, licensing and provenance; a final
hardening pass with a time-limited final audit. Verdict: ready for an alpha with documented
limitations. Reports: [m5.5/report/M5.5-COMPLETE-REPORT.md](m5.5/report/M5.5-COMPLETE-REPORT.md)
(complete), [m5.5/report/M5.5-report.md](m5.5/report/M5.5-report.md),
[m5.5/report/HARDENING-REPORT.md](m5.5/report/HARDENING-REPORT.md).

The plan it followed:
- Resolve every verified release-blocking defect from the M5 audit; fix or explicitly defer
  the rest with a justification.
- Technical debt, compatibility testing, packaging, licensing and provenance, documentation,
  CI and reproducible release benchmarks.
- **Final audit (mandatory).** M5.5 ends with a second comprehensive audit, also limited to
  30 minutes of elapsed wall-clock time. It must:
  - verify that the release-blocking M5 audit findings were resolved;
  - review the fixes for correctness regressions;
  - look for newly introduced defects;
  - verify documentation and compatibility claims;
  - check distribution artifacts and dependencies;
  - confirm that the alpha's limitations are communicated accurately;
  - decide whether Vili is ready for public alpha distribution.

  It ends with one recommendation: **ready for alpha**, **ready with documented non-blocking
  limitations**, or **not ready**, with the specific blockers. If it finds a new
  release-blocking defect, nothing is released until that defect is fixed and independently
  verified. Neither audit is permission to publish.

### v0.1.0-alpha.1 — First public alpha release
Released on 2026-12-16 under the Apache License 2.0: a native-only build for Apple Silicon
macOS with the Odin `base` and `core` libraries, built reproducibly by `release/build.sh` from
the tagged commit. Release notes: [docs/release/RELEASE-NOTES.md](docs/release/RELEASE-NOTES.md).

### M6 — Native backend optimization and comparative performance
Scope as briefed on 2026-12-17: machine-code quality of the native backend, robustness, and
a comparison against official Odin, Cranelift and Apple Clang. Done:
- a block-local OIR cleanup before native code generation (aggregate copy elimination,
  forwarding, folding, dead code);
- definite-assignment zero-initialisation, unused-slot elimination, cold failure calls,
  caller-saved homes for locals not live across calls, a single-instruction `u128` high
  multiply;
- branch relaxation, stack probing and large stack-argument areas.

Generated programs run up to 60% faster than at v0.1.0-alpha.1 (the standard-library
programs 44–51%), beat official `-o:none` on 11 of 12 workloads, and their `__text` is
28–29% smaller (wall clock measured on battery, with approval). Report:
[m6/report/M6-report.md](m6/report/M6-report.md), audit
[m6/report/M6-AUDIT.md](m6/report/M6-AUDIT.md).

M6 also made compiling slower: its code generation phase took 53–78% more instructions,
and on one program twice the time (the report's "about 40%" understated it; see the
correction at the top of the report). M6.5 recovered it.

### M6.5 — Compile latency and code generation follow-up
Recovered M6's compile-time overhead while keeping its runtime gains: cheaper liveness and
definite-assignment analyses, frontend allocation and lexing improvements; home sharing
between locals that are never live together (registers and stack slots), cold-block
layout; `#no_bounds_check` and `-no-bounds-check`; the minor M6 audit findings. Report:
[m6.5/report/M6.5-report.md](m6.5/report/M6.5-report.md).

Still open after M6.5: DWARF debug information, atomics, reuse of memory slots
(aggregates), specialised map lowering (R-39), live-range splitting.

### v0.1.0-alpha.2 — Second public alpha release
M6 and M6.5, released on 2026-12-19. Changes: [CHANGELOG.md](CHANGELOG.md).

### M7 — Real-world Odin compatibility
M7 replaced the incremental-compilation milestone planned here before; its brief made
practical compatibility with existing, unmodified Odin projects the objective, and kept
incremental compilation for later. Done:
- language features: `[dynamic; N]T`, dynamic array and map literals, atomics and fences,
  `bit_field`, `#align` up to 4096, `#soa` (most forms), array arithmetic, enums and
  bit_sets with endian-specific bases, composite map keys, `for x in Enum_Type`,
  `auto_cast`, foreign variables, complex and quaternion arithmetic, `#load` and the other
  compile-time file directives (with dependency export for future incremental builds),
  `alloca`, the cycle counter, shuffles and swizzles, and many smaller items;
- two of the four pinned real-world projects build unmodified and pass functional checks
  (ols: 1081/1081 tests and LSP responses identical to official's build; odin-http's
  minimal server: HTTP responses identical to official's), and markdown-preview passes all
  six of its test packages;
- whole-package checks of 202 of 272 `core` directories pass (74 at the start), with no
  wrong rejections in the survey;
- engineering assurance: a structure-aware differential fuzzer with the official compiler
  as the oracle, `scripts/` for reproducible verification ([VERIFYING.md](VERIFYING.md)),
  two new CI jobs (not yet run on GitHub), [docs/INVARIANTS.md](docs/INVARIANTS.md),
  [docs/DECISIONS.md](docs/DECISIONS.md), a maintainability review and
  [REVIEW-GUIDE.md](REVIEW-GUIDE.md);
- a 30-minute final audit, which found a silent miscompilation (`soa_zip` with named
  arguments out of field order) and three other defects, all fixed with tests; two
  low-severity items remain open.

Compile and generated-code instruction counts stayed within about 1% of alpha.2 on the
M6.5 workloads; generated-code wall time was not re-measured. Evidence:
[m7/report/WORKLOG.md](m7/report/WORKLOG.md), [m7/report/M7-AUDIT.md](m7/report/M7-AUDIT.md),
[m7/results/](m7/results).

Deferred by M7, as its brief allowed:
- Objective-C interop (blocks karl2d and markdown-preview's app on macOS);
- comprehensive SIMD (38 `simd_*` intrinsics, `#simd` parameters of `"c"` procedures, NEON
  intrinsics);
- matrix types (karl2d's first blocker);
- `-build-mode:static` and `-build-mode:shared` (ABI, symbol visibility and linkage could
  not be shown to match; not yet scheduled);
- inline assembly, and `intrinsics.syscall` with it;
- specialised map lowering (to M9).

Open at the end of M7: `#soa` pointers and `for &v in` over `#soa`, constant `#partial`
enumerated-array indexing without a diagnostic (both done in M7.5), and the other items in
[docs/release/KNOWN-LIMITATIONS.md](docs/release/KNOWN-LIMITATIONS.md).

### M7.5 — Compatibility hardening, SIMD and engineering assurance
Done:
- SIMD: all 71 `simd_*` intrinsics, NEON instructions for 16-byte vectors, `#simd` values
  in `"c"` calls (checked against Apple Clang), and the AArch64 intrinsics that
  `core:simd/arm`, `core:hash` and `core:crypto` bind to ([docs/SIMD.md](docs/SIMD.md));
- `#soa` pointers, `for &v in` over `#soa`, `#soa[dynamic; N]T`, bit_sets wider than 64
  bits, and smaller language items;
- correctness: seven silent miscompilations, all in code older than M7.5 (the order of
  evaluation in assignments, since M3; file-private `@(init)` procedures of library
  packages; four in M7's `#soa` lowering; float `simd_reduce_min`/`max`, since alpha.2),
  and wrong rejections and missing diagnostics, each fixed with a regression test. The sweep
  of 375 upstream test targets found no remaining wrong rejections;
- `vili test`: a process per test and upstream's tracking allocator (leak checking);
- engineering assurance: of the 13 previously unchecked invariants, six now checked, one
  partly and six left with documented reasons; of the 17 open maintainability findings,
  16 fixed and one partly; the fuzzer extended to SIMD and the new types, the
  sweep harness reviewed, a codebase census ([docs/CODEBASE-CENSUS.md](docs/CODEBASE-CENSUS.md));
- real-world projects: ols with leak checking, four odin-http examples, markdown-preview;
  karl2d still blocked by matrices and Objective-C.

Evidence: [m7.5/report/M7.5-report.md](m7.5/report/M7.5-report.md) and [m7.5/](m7.5).

### v0.1.0-alpha.3 — Third public alpha release
M7 and M7.5, released on 2026-12-20. Changes: [CHANGELOG.md](CHANGELOG.md).

## Planned

### Incremental compilation (not yet scheduled)
Planned as M7 before M7 was redirected to real-world compatibility. M7 records the files
that compile-time directives read, so that a cache can track them.
- A per-package object cache, proven identical to clean builds.
- Parallel checking.
- Memory tuning.

A custom linker is not planned unless measurements show Apple `ld` dominates rebuilds.

### M8 — Expanded language compatibility
`bit_field` and most of `#soa` were done in M7, SIMD in M7.5. Remaining:
- Objective-C interop.
- Matrices.
- `asm` templates and `syscall`.
- The remaining `#soa` forms (`#soa_split`, literals of `#soa` slices and dynamic arrays).
- The `using` statement and imaginary literals.
- Broader upstream test suites.

### M9 — Release optimization
Odin-specific optimizations (inlining, bounds-check elimination, a stronger register allocator), measured against the official compiler's `-o:speed`. Specialised map lowering (R-39), which M7 did not implement.

### M10 — Cross-platform support
Additional targets such as x86-64 Linux and Windows, reusing OIR and the backend framework. Requires separate approval.
