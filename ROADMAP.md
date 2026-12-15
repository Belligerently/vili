# Vili roadmap

Vili is developed in milestones. Each milestone ends with a written report and reproducible evidence, and the next one starts only after explicit approval. Scope and order may change based on what each milestone measures. No release dates are planned.

| Milestone | Objective | Status |
|---|---|---|
| M0 | Reference benchmarking | Complete |
| M1 | Minimal working compiler | Complete |
| M2 | Original native backend | Complete |
| M3A | Frontend architecture and targeted improvements | Done: acceptance criteria met, including timed benchmarks on AC power |
| M3B | Type system, memory operations and aggregate ABI | Done; awaiting review |
| M4 | Runtime compatibility | Planned |
| M5 | Standard library compatibility | Planned |
| M6 | Native backend feature parity | Planned |
| M7 | Incremental compilation | Planned |
| M8 | Expanded language compatibility | Planned |
| M9 | Release optimization | Planned |
| M10 | Cross-platform support | Planned |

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

## Planned

### M3A — Frontend architecture and targeted improvements
Status: implemented and verified (`m2/verify.sh` 27/27, behavior-preservation check with 0 differences). Report: [m3/report/M3A-report.md](m3/report/M3A-report.md). Timed on AC power at the gate: frontend on S5 119.2 → 48.5 ms, `vili build --backend native` on S5 196.1 → 105.1 ms, generated code unchanged (report §15).

Prepare the frontend for the full language before it grows, as recommended in the M2 report (§28):
- syntax trees stored in arenas;
- interned type identifiers;
- separate name-resolution, type-checking and constant-evaluation passes;
- compact semantic side tables;
- a more compact OIR representation.

### M3B — Type system, memory operations and aggregate ABI
Status: implemented and verified; awaiting review. Report: [m3/report/M3-report.md](m3/report/M3-report.md).
- Structs, arrays, slices, strings, pointers, enums, unions, `distinct` and `bit_set`.
- Procedure groups, multiple results and `defer`.
- The Odin calling convention with a trailing `context` pointer (a placeholder until the runtime exists).
- The arm64 C ABI for aggregates (homogeneous float aggregates, indirect results), shared by both backends.
- One package made of several files (no `import` yet).

### M4 — Runtime compatibility
Compile the official `base:runtime` unmodified, including:
- type information, maps, dynamic arrays and `any`;
- `when` and build tags;
- initialization order and `@(init)`/`@(fini)`.

Subset mode is removed.

### M5 — Standard library compatibility
- An unmodified `core:fmt` "hello world".
- Selected `tests/core` packages.
- A parser that accepts every `.odin` file in the pinned upstream tree.

### M6 — Native backend feature parity
The native backend reaches Cranelift's coverage of the corpus and adds:
- DWARF debug information;
- thread-local storage;
- atomics.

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
