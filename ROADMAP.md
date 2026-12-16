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
| M5 | Standard library compatibility and alpha feature completion | In progress |
| M5.5 | Stabilization, release preparation and final audit | Planned |
| v0.1.0-alpha.1 | First public release | Subject to explicit approval |
| M6 | Native backend improvements and feature parity | Planned |
| M7 | Incremental compilation | Planned |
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

## Planned

### M5 — Standard library compatibility and alpha feature completion
Brief: [m5/BRIEF.md](m5/BRIEF.md).
- An unmodified `core:fmt` "hello world", then practical programs using `core:fmt`, `core:c`,
  `core:os`, `core:strings`, `core:unicode/utf8` and `core:mem`.
- The language features those packages need (parametric polymorphism and specialization,
  `where`, polymorphic aggregates, variadics, `#load`, `-define`, enumerated arrays,
  `bit_field`, reflection).
- Standard-library-inclusive benchmarks against official `-o:none` and `-o:minimal`.
- Ends with a **30-minute pre-alpha audit** of the whole project and a prioritized M5.5
  backlog, then the feature freeze.

### M5.5 — Stabilization and release preparation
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

### v0.1.0-alpha.1 — First public release
Only with explicit approval, after the M5.5 final audit. The licence must be chosen first.

### M6 — Native backend improvements and feature parity
The native backend reaches Cranelift's coverage of the corpus and adds:
- DWARF debug information;
- atomics;
- aggregate-code quality (copy elimination, stack-slot reuse, fewer spills).

If its gains hold, it becomes the default debug backend and the Cranelift backend is retired or made optional.

### M7 — Incremental compilation
- A per-package object cache, proven identical to clean builds.
- Parallel checking.
- Memory tuning.

A custom linker is not planned unless measurements show Apple `ld` dominates rebuilds.

### M8 — Expanded language compatibility
- Objective-C interop.
- SIMD, matrices, `#soa` and `bit_field`.
- `asm` templates.
- Broader upstream test suites.

### M9 — Release optimization
Odin-specific optimizations (inlining, bounds-check elimination, a stronger register allocator), measured against the official compiler's `-o:speed`.

### M10 — Cross-platform support
Additional targets such as x86-64 Linux and Windows, reusing OIR and the backend framework. Requires separate approval.
