# M2 Gate B report: an original native backend for odinc

**Date:** 2026-12-13
**Scope:** M1 correctness review and the bounded M2 feasibility experiment, as authorized ("M1 Review, M2 Authorization and Gate B").
**Status:** stopped at Gate B, awaiting review. M3 has not been started.
**No git commit has been made.** A local checkpoint is recommended (§29).

**Labels:**
- **[V]** verified by a reproducible run in this milestone
- **[E]** engineering estimate
- **[R]** recommendation
- **[Q]** unresolved question

Raw evidence is listed in §30. Every measured number comes from `m2/results/summary.json`, rendered in `m2/results/tables.md` and `m2/results/codestats.md`.

---

## 1. Executive summary

**In plain terms.**
- We wrote our own code generator for Apple Silicon: about 2,600 lines of Rust that turn odinc's intermediate code (OIR) directly into machine code and object files, with no LLVM or Cranelift.
- **Correctness.** On everything the M1 language subset can express, it produces correct programs:
  - It agrees with the official Odin compiler, the OIR interpreter and Cranelift on the whole test corpus, on 2,100 randomly generated programs, a randomized C↔Odin calling-convention matrix, random OIR modules, and fuzzed inputs.
  - Its instruction encodings match LLVM's assembler and Apple's assembler byte for byte.
- **Speed.** It generates code **about 13× faster than Cranelift** (geometric mean over 25 workloads; range 8–22×) and allocates 6–15× less memory while doing so.
- **Generated code.** Runs about as fast as Cranelift's (geometric mean 0.60 vs 0.62 of official `-o:none` time). Code size is within −36% to +33% of Cranelift's.
- **Weak spots.** All are measured, and each has a known remedy:
  - **Spilling:** under heavy register pressure, native spills twice as much as Cranelift.
  - **Frames:** native's frames are larger.
  - **Peak memory:** native's peak memory above the input is not lower than Cranelift's. Total allocation is much lower, but native holds all machine code until the object is written.
- **Recommendation [R]:** continue with the original backend as the intended long-term default for debug builds (§27), with Cranelift kept temporarily as a reference.

**Key measurements [V].**

| Question | Result |
|---|---|
| Correctness on the supported subset | Corpus, 2,100 generated programs, ABI matrix, 500 random OIR modules, encoder (≈86k instructions vs two assemblers), unwind, fuzzing: **0 known miscompilations** (§12–15) |
| Backend throughput, identical verified OIR | native **35–132 ns/OIR instruction** (35–71 at 1M); Cranelift 487–1,814. Speedup **median 12.3×, geometric mean 12.9×, range 8.3–21.9×** |
| CPU instructions retired per OIR instruction | native 465–1,747; Cranelift 8,077–23,474 (**10–20× fewer**) |
| M1 baseline (Cranelift on S5, 451k insts) | M1: ≈515 ns/inst (233 ms). Re-measured in-process on the same OIR: **502 ns/inst** (Cranelift), **41 ns/inst** (native) |
| Bytes allocated by the backend | **6–15× fewer** than Cranelift (e.g. 219 vs 1,282 MB at 1.34M instructions) |
| Peak memory above the input OIR | Mixed: from 0.45× to 2.1× Cranelift's (§18) |
| End-to-end `odinc build` of S5 (≈100k-line M1 program) | **202 ms** native vs 424 ms Cranelift vs 1,174 ms official `-o:none`. Not equal work: §16. |
| Generated-code speed (7 runtime workloads) | Geometric-mean time ratio to official `-o:none`: native **0.60**, Cranelift 0.62, official `-o:minimal` 0.83, native-baseline 3.07 |
| Machine-code size vs Cranelift | 0.64×–1.33× (S5: 1.25×) |
| Native backend size | 2,639 lines (+89 test lines), no `unsafe`, one dependency (`object`) |

---

## 2. M1 correctness review and resolved issues

The mandatory review (§6 of the authorization) is documented in detail in `docs/M2-PROGRESS.md`, Stage A.

| Item | Finding | Resolution |
|---|---|---|
| 6.1 f32 constant rounding | M1 rounded rational→f64→f32 (double rounding) | Single rounding exactly as upstream, plus upstream's deliberate integer→f32 double rounding. 139 boundary constants checked against an exact model, plus regression tests. |
| 6.2 bignum/rationals | Integer literals capped at 128 bits; bitwise ops on more than 127 bits unsupported; slow division | Arbitrary-size literals; infinite two's-complement bitwise ops; Knuth D. 150 programs and 8,998 value checks against Python, 0 mismatches. |
| 6.3 stacks | Unbounded `else if` recursion (175 MiB RSS for 20k links) | Counted as nesting. Frontend stack 256→128 MiB, interpreter stack 1 GiB→128 MiB. Limits tests run at the exact stack sizes. |
| 6.4 verifier | Missing invariants | Unique non-empty symbols, extern signature checks, exact f32 constants, entry block without predecessors. `Verified` wrapper: backends cannot receive unverified OIR. 57 negative tests. |
| 6.5 Cranelift variadics | Workaround unvalidated | Validated against independent C (`va_arg`) in the ABI matrix. The native backend implements the real convention. |
| 6.6 contract | Gaps | `docs/M1-SUBSET.md` extended: float rounding, big literals, `0h` hex floats. |

**Issues found during M2 by the expanded generators** (all fixed, with regression tests):
- an `if` body followed on the next line by a `{` block was a parse error (`094_block_after_if`);
- run-time float ÷ constant zero was wrongly rejected (`095_float_div_by_const_zero`);
- one generator bug: constant ÷ folded zero is invalid Odin.

**Official compiler finding F1 (unchanged from Stage A).** An exported `proc "c"` returning a u8/u16 constant with the top bit set does not zero-extend the result. odinc stays ABI-correct, not bug-compatible; the ABI matrix records this as a known official deviation.

---

## 3. Native backend architecture

Full description: `docs/NATIVE-BACKEND.md`.

```
odinc frontend ─► OIR ─► verify ─► Verified OIR ─┬─► interpreter (oracle)
                                                 ├─► codegen_cranelift (temporary, D2a)
                                                 └─► codegen_native
                                                       per function: pre-pass ─► fused select/assign/encode
                                                                     ─► frame ─► branch fixups
                                                       macho: sections, symbols, relocations, compact unwind
                                                     ─► Mach-O .o ─► clang/ld ─► executable
```

- **Single pass per block.** The emitter writes 32-bit words straight into a buffer. There is no machine IR, no global liveness and no graph colouring.
- **Two register strategies**, both always available and both tested:
  - `native` (fast): block-local linear scan plus loop-weighted register homes for locals;
  - `native-baseline`: everything lives in stack slots.

---

## 4. Repository and dependency structure

| Crate | Role | Production deps |
|---|---|---|
| `oir` | IR, verifier, interpreter | std |
| `odinc` | Driver and frontend. Features: `cranelift`, `native` (default: both) | `oir`, and optionally the backends below |
| `codegen_native` | **New:** original AArch64 backend | `oir`, `object` 0.40.0 (`write_core`, `macho`, `std` only) |
| `codegen_cranelift` | Temporary backend | Cranelift 0.138.1 (40 crates) |
| `difftest` | Testing and benchmarking harness | `odinc`, `oir`, `codegen_native`, optional `codegen_cranelift` |

**Native-only dependency graph [V].** `cargo tree -p odinc --no-default-features --features native` gives:
- `odinc`, `oir`, `codegen_native`;
- `object`, `crc32fast`, `hashbrown`, `indexmap`, `memchr`, `foldhash`, `equivalent`, `cfg-if`.

No `cranelift-*`, `regalloc2`, `gimli`, `wasmtime-*` or LLVM crate appears. All are MIT/Apache/Zlib-licensed. Provenance: `docs/PROVENANCE.md`.

**`unsafe` [V]:**
- `codegen_native` has `#![forbid(unsafe_code)]`.
- The workspace denies `unsafe`, with two documented local exceptions:
  - `odinc/src/sys.rs` (libc FFI, from M1);
  - `difftest/src/bench.rs`: a counting `GlobalAlloc` that forwards to `System`, test tooling only.

---

## 5. Supported instructions and OIR operations

- **OIR:** every instruction and terminator of the M1 subset. No OIR construct is rejected by the native backend. The lowering of each is in `docs/NATIVE-BACKEND.md` §2.
- **Rejected explicitly (errors, never miscompiles):**
  - functions whose code exceeds the ±1 MiB conditional-branch range (more than about 100k OIR instructions in one function);
  - frames of 16 MiB or more.

  Neither occurs in any test or benchmark workload. The largest workload function has ~20k instructions.
- **A64 instructions used:**
  - integer arithmetic and logical (immediate, shifted register, bitmask immediate);
  - `madd`/`msub`, `sdiv`/`udiv`, variable shifts, bitfield moves (`sbfm`/`ubfm` and aliases), `csel`/`cset`, `movz`/`movn`/`movk`;
  - loads and stores (scaled, unscaled, `ldp`/`stp` pre/post/offset);
  - `b`, `bl`, `b.cond`, `cbz`/`cbnz`, `ret`, `brk`, `adrp`;
  - FP arithmetic, `fcvt`, `scvtf`/`ucvtf`, `fcvtzs`/`fcvtzu`, `fcmp`, `fcsel`, `fmov` (register, GP↔FP, imm8).

---

## 6. Instruction encoding implementation

`enc.rs` (878 lines) is written from the Arm ARM encoding diagrams.

**Checks:** every operand field is checked:
- register class, and SP vs ZR legality for each field;
- immediate range and scaling;
- bitmask and FP-immediate representability;
- branch range and alignment;
- shift kind.

An invalid operand is an `EncError`, never a wrong word.

**Policy rejections:** two CONSTRAINED UNPREDICTABLE pair forms (§3 of `docs/NATIVE-BACKEND.md`).

**Unit tests:**
- 35 hand-checked words;
- invalid-operand rejection;
- all 5,334 64-bit and 1,302 32-bit logical immediates round-tripped through an independent `DecodeBitMasks`;
- all FP imm8 values.

---

## 7. Register allocation implementation

**Fast mode, in one pass** (see `docs/NATIVE-BACKEND.md` §5):
- linear scan per block;
- callee-saved registers for values live across calls;
- spill the new value when a pool is empty (no eviction);
- local homes ranked by accesses × 8^loop-depth;
- `LocalGet` aliasing;
- coalescing into homes and ABI argument and return registers;
- compare+branch fusion;
- immediate folding;
- narrow integers with unspecified upper bits.

**What fast mode buys over the baseline [V]:**

| | Fast vs baseline |
|---|---|
| Compile time | Native fast is **1.07–1.75× faster to compile** than baseline, because it emits about 2–4× fewer instructions |
| Generated code size | 2.3–3.9× smaller |
| Run time | 2.7–9.9× faster (§19) |

**Allocation quality vs Cranelift's regalloc2, from static counts of stack loads and stores in the objects (`codestats.md`) [V]:**

| Workload | native | Cranelift | Note |
|---|---|---|---|
| small, branch, float, arith (1M) | 0% stack ops | ≈0% | |
| call (1M) | 1.8% | 2.1% | |
| large (1M) | 11.0% | ≈0% | Only up to 10 locals get register homes in a leaf; the rest live in slots |
| pressure (1M) | **31.6%** | 15.4% | Spill-on-exhaustion without eviction |
| baseline | 58–76% | | |

---

## 8. Stack frame and ABI implementation

**Frame:**
- frame record (`stp x29,x30,[sp,#-16]!; mov x29,sp`), then one `sub sp`;
- callee-saved pairs at `[x29,#-16k]`;
- one shared epilogue per function;
- 16-byte alignment.

**ABI** (Apple arm64, verified against clang output):
- x0–x7 / v0–v7;
- fixed stack arguments packed at natural alignment;
- the caller extends narrow arguments, and the callee re-extends narrow stack arguments when loading them;
- variadic arguments always on the stack in 8-byte slots;
- narrow results extended by the callee;
- x19–x28 / d8–d15 callee-saved;
- x18 never used.

**Frame sizes vs Cranelift [V]:** native's frames are larger. Median 48 vs 32 bytes on small functions, 80 vs 32 on S5, 304 vs 240 on high-pressure functions. Causes:
- native saves callee-saved registers in pairs and uses them for local homes even in some leaf functions;
- its spill slots are reused only per block.

**Compact unwind** is FRAME-mode encoding for every function. Verified by libunwind in `difftest unwind` (§15).

---

## 9. Mach-O generation and linking

`object` 0.40 serializes:
- the `MH_OBJECT` header, `LC_BUILD_VERSION` macOS 11.0, `MH_SUBSECTIONS_VIA_SYMBOLS`;
- `__text`, `__data`, `__const` and `__LD,__compact_unwind`;
- relocations: BRANCH26, PAGE21, PAGEOFF12 and UNSIGNED.

Our code decides the layout, symbols and relocations. Linking goes through `clang` → Apple `ld` (ld-27106.1), the same as Cranelift objects; ld builds `__unwind_info` and ad-hoc signs.

**Determinism [V]:**
- byte-identical objects on repeated compiles in both modes (`tests/object.rs`);
- every `difftest oir` compile is done twice and compared.

---

## 10. Demonstration: a native executable without LLVM or Cranelift [V]

`m2/verify.sh` step `native_only_binary`:
1. Builds `odinc` with `--no-default-features --features native`. `odinc --backends` lists only `native` and `native-baseline`.
2. Compiles `tests/odin/run/070_recursion.odin` and runs it, with output identical to the official compiler's (the program is in the corpus).
3. Shows that `--backend cranelift` is refused: *"backend 'cranelift' is not available in this build (available: native, native-baseline)"*.

**What runs on the production path:** the native-only build's code generator contains only our encoder and `object`'s writer. External tools are invoked only for linking (`clang` → `ld`), which M1 and the official compiler also use.

---

## 11. Native-only configuration verification [V]

| Configuration | Command (target dir) | fmt | clippy `-D warnings` | tests |
|---|---|---|---|---|
| Default (Cranelift + native) | `--workspace` (`target/clippy`) | pass* | pass* | 25 tests pass |
| Native-only | `-p odinc --no-default-features --features native`; `-p difftest --no-default-features` (`target/cfg-native`) | — | pass (odinc; difftest pass*) | 25 tests pass |
| Frontend/interpreter-only | `-p odinc -p oir --no-default-features` (`target/nofeat`) | — | pass | 20 tests pass |
| Dependency graph | `cargo tree` (native-only): no cranelift/regalloc/llvm/gimli/wasmtime | | | pass: only `odinc`, `oir`, `codegen_native`, `object` and its 7 support crates |

\* The first pass of `m2/verify.sh` flagged formatting in two new files and three clippy lints, all in test tooling (`difftest/src/bench.rs`, `codegen_native/tests/object.rs`). They were fixed (formatting and helper renames, no behaviour change), and the steps were re-run: `*_rerun.log` in `m2/results/verification/`. All passed. After rebuilding, `bench-check` and `unwind` were re-run as a sanity check and passed.

---

## 12. Differential testing results [V]

The oracle is always the official `odin build -o:none` (dev-2026-12, 709b1cf). Each program is also run under the OIR interpreter and under each odinc backend: cranelift, native and native-baseline.

| Test | Result |
|---|---|
| Corpus (`difftest corpus`) | **138/138**: run 84, abi 4, reject 36 (position + category), unsupported 14. Every run/abi program matches the official compiler under the interpreter and all three backends. |
| Generated programs (`difftest gen 2100 2026`) | **2,100/2,100** (40 statements each; official vs interpreter vs Cranelift vs native vs native-baseline) |

**About the gate runs:**
- The first 2,100-program run found one failure. It was a generator bug (constant ÷ folded zero, which Odin rejects at compile time and odinc rejects identically), not a compiler bug. It was fixed, and the re-run gave 2,100/2,100.
- The final run above uses the final binaries.

**Known supported-subset miscompilations: none.** Every defect found in M2 was fixed with a regression test. Native-specific defects were caught during bring-up, before any gate run.

---

## 13. Randomized ABI results [V]

`difftest abi 400 77`: **400/400** under Cranelift, native and native-baseline. 29 programs contain checks that only the official compiler fails (F1).

Each program contains:
- C↔Odin calls in both directions, with 0–20 arguments of every scalar class, narrow types with every extension, and stack arguments;
- variadic C callees reading up to 14 promoted varargs after 0–10 fixed arguments;
- C↔Odin recursion;
- inline-asm checks that callee-saved registers are preserved.

C is compiled by clang at `-O0` and `-O2`. Expected values are embedded literals, and floats are compared bit-exactly.

Checks that fail only for the official compiler are the known F1 deviation. odinc must pass every check under every backend.

---

## 14. Instruction encoding validation results [V]

`difftest enc 30000 SEED` (seeds 1, 2, 3). Every valid case must be byte-identical with **both** llvm-mc 22.1.8 and the clang 21 integrated assembler. Every negative case must be rejected by our encoder and by llvm-mc.

| Seed | Result |
|---|---|
| 1 | 28,742 valid instructions identical with llvm-mc and clang; 942 invalid rejected by both; 72 unpredictable forms rejected by policy; **0 failures** |
| 2 | 28,702 valid; 1,007 invalid rejected by both; 61 by policy; **0 failures** |
| 3 | 28,692 valid; 1,004 invalid rejected by both; 76 by policy; **0 failures** |

Unit tests: 4 encoder tests (§6), all passing.

---

## 15. OIR-level testing and fuzzing results [V]

| Test | Result |
|---|---|
| Random OIR modules vs interpreter (`oir 500 99`) | **500/500** modules (288,022 OIR instructions), interpreter = native = native-baseline = Cranelift; every object byte-identical across two compiles |
| Planted-bug check (AShr-by-constant via `ubfm`) | Detected in 3/60 modules. Minimized from 1,029 to 63 lines of OIR. Reverted. |
| Unwind (`difftest unwind`) | native and native-baseline: driver frame reached in 4 steps, 0 wrong recovered registers, 0 clobbered. Cranelift: no unwind info (known limitation of that backend). |
| Fuzzing (`fuzz 60000 77`; every accepted input must verify and compile under all three backends) | 60,000 inputs; 1,969 accepted, verified and compiled by all three backends; **0 failures** |
| Benchmark workloads vs interpreter (`bench-check`; 7 kinds × 10k/100k/1M during benchmarking, 7 × 100k in the final run) | 21/21 during benchmarking; final 7/7 |

**Fuzzing tool.** Coverage-guided fuzzing (cargo-fuzz) needs nightly Rust, which was not installed (no approval). The in-process mutational fuzzer from M1 was extended to native instead.

---

## 16. Compilation performance comparisons [V]

### 16.1 Backend only, identical verified OIR (the primary fair comparison)

**Method:**
- `difftest bench`: the workload is generated (or lowered by the odinc frontend) and verified **before** any timing.
- Each backend compiles the same `Verified` module in-process: one cold compile (with allocation counting), then 3–20 timed warm repetitions.
- Each measurement is a separate process under `/usr/bin/time -l`, with 2 s cooldowns, on AC power. No thermal warnings were recorded before or after.

**Equal work** (§11.5 of the authorization):
- one thread each;
- no debug info on either side;
- Cranelift at `opt_level=none`;
- same object format and linker.

**Differences in work:**
- native also emits compact unwind (Cranelift emits none);
- Cranelift accesses globals through the GOT (`is_pic`);
- Cranelift's figure includes its OIR→CLIF translation, which a production Cranelift path would also need.

| Workload | OIR insts | native ns/inst | baseline | Cranelift | Speedup |
|---|---:|---:|---:|---:|---:|
| small (1M) | 1,336,845 | 71 | 95 | 806 | 11.4× |
| large (1M) | 1,018,749 | 35 | 53 | 775 | 21.9× |
| branch (1M) | 1,037,893 | 37 | 59 | 508 | 13.7× |
| arith (1M) | 1,048,784 | 47 | 70 | 819 | 17.5× |
| float (1M) | 1,074,372 | 38 | 61 | 553 | 14.5× |
| call (1M) | 1,234,516 | 68 | 88 | 1,045 | 15.3× |
| pressure (1M) | 1,047,045 | 59 | 77 | 1,131 | 19.3× |
| S5 (M1 synthetic, via frontend) | 451,027 | 41 | 64 | 502 | 12.2× |
| corpus (84 small programs) | 17,509 | 132 | 142 | 1,814 | 13.7× |

All 25 workloads (7 kinds × 3 sizes, S3–S5, corpus) are in `tables.md`: median speedup **12.3×**, geometric mean **12.9×**, range **8.3×** (branch, 10k) to **21.9×** (large, 1M).

**Variance.** Cells under ~10 ms per compile (10k and 100k sizes) show a persistent CV of 9–19%. Following the M0 rule, each was re-run at most twice, and the figures above use the pooled median of all attempts; every attempt is kept in `raw/`. All 1M cells have CV ≤ 4.4%. The instructions-retired figures (§17) are not affected.

### 16.2 End to end (`build`: source → linked executable)

| Workload | official -o:none | official -o:minimal | odinc Cranelift | odinc native | odinc native-baseline |
|---|---:|---:|---:|---:|---:|
| S3 (55 procs) | 97.3 ms | 96.3 ms | 38.6 ms | 35.5 ms | 35.5 ms |
| S4 (550 procs) | 194.4 ms | 181.0 ms | 74.4 ms | 51.4 ms | 53.0 ms |
| S5 (5,500 procs) | 1,174.4 ms | 1,090.0 ms | 423.7 ms | **201.8 ms** | 220.1 ms |

**Not equal work [V].** The official compiler also:
- compiles and links `base:runtime`;
- builds type info;
- runs LLVM;
- supports the whole language.

odinc implements the M1 subset in subset mode (`main` emitted directly, no runtime, no debug info). These numbers are therefore **not** a claim that odinc is faster than Odin. They show where time goes in our pipeline.

**odinc S5 phases** (median ms, `--timings`):

| Phase | native | Cranelift |
|---|---:|---:|
| parse | 72.1 | 73.1 |
| check | 36.6 | 36.5 |
| lower | 17.8 | 18.1 |
| verify | 4.4 | 4.3 |
| **codegen** | **30.6** | **236.5** |
| write_object | 0.5 | 0.4 |
| link | 33.0 | 32.5 |

With native, **code generation falls from 58% to 15% of odinc's build time**, and the frontend (parse + check + lower: 126 ms) becomes the largest cost. This matches §13's warning about frontend performance.

---

## 17. Backend throughput and instructions retired [V]

**CPU instructions retired per OIR instruction** (median of the warm repetitions, from `proc_pid_rusage`). This metric is unaffected by clock frequency and thermal state.

| Workload | Native | Cranelift | Ratio |
|---|---:|---:|---:|
| large, 1M | 465 | 9,454 | 20× |
| branch, 1M | 681 | 8,366 | 12× |
| float, 1M | 665 | 8,469 | 13× |
| arith, 1M | 714 | 11,771 | 16× |
| S5 | 764 | 8,077 | 11× |
| pressure, 1M | 1,065 | 19,608 | 18× |
| call, 1M | 1,239 | 15,548 | 13× |
| small, 1M | 1,303 | 13,007 | 10× |
| corpus | 1,747 | 23,474 | 13× |

These ratios agree with the wall-clock ratios.

**Phase split, small 1M (ms):**

| Backend | Phases |
|---|---|
| native | codegen 76.8, object 17.2 |
| Cranelift | translate 84.6, codegen 969.5, object 11.1 |

- Cranelift's OIR→CLIF translation alone costs about as much as native's entire code generation.
- Native's object writing is slower than Cranelift's (17.2 vs 11.1 ms). It is native's largest remaining non-codegen cost on call-heavy workloads: about 15% of the total (§20).

---

## 18. Peak memory measurements [V]

| Workload | Bytes allocated, native | Bytes allocated, Cranelift | Peak footprint above the input OIR, native | Peak footprint above the input OIR, Cranelift |
|---|---:|---:|---:|---:|
| small (1M) | 219 MB | 1,282 MB | 63 MB | 60 MB |
| large (1M) | 82 MB | 465 MB | 13 MB | 29 MB |
| call (1M) | 183 MB | 1,300 MB | 49 MB | 32 MB |
| pressure (1M) | 181 MB | 848 MB | 47 MB | 23 MB |
| S5 | 47 MB | 275 MB | below the OIR's own peak | below the OIR's own peak |

- **Bytes allocated:** total during one compile.
- **Peak footprint above the input OIR:** `phys_footprint_peak` after the first compile minus before it.

**Interpretation:**
- Native allocates **6–15× fewer bytes**, so it is far cheaper for the allocator.
- Its **peak** memory is *not* consistently lower. Native keeps every function's `FuncCode` (words and relocations) until `macho::write`, which copies them into `object`'s builder and then serializes a third copy. Cranelift streams each function into its object module.
- **Remedy [E]:** append each function to the section as soon as it is compiled, or write Mach-O directly into the output buffer. This should bring the peak to roughly one copy of the machine code. It was not done in M2, to keep the measured binary unchanged.
- **Whole-process peak RSS** for S5 is 142.9 MB in every odinc configuration. The frontend's AST and the OIR dominate: the OIR alone takes roughly 70 bytes per instruction (§28).
- The official compiler peaks at 415 MB on S5 at `-o:none` (not equal work).

---

## 19. Generated executable performance and size [V]

**Method:**
- Seven runtime workloads (`m2/bench/bench.py`, `RUNTIME`). The iteration count comes from a C helper at run time (`bench_n()` reading `BENCH_N`), so no compiler can fold the work.
- Each workload prints a checksum. **All five executables printed identical output before timing.**
- Times are medians of 10 runs (hyperfine, 2 warmups). In parentheses: ratio to official `-o:none`.

| Workload | official -o:none | official -o:minimal | Cranelift | native | native-baseline |
|---|---:|---:|---:|---:|---:|
| R1 integer + division | 218 ms | 86 (0.39) | 95 (0.44) | **73 (0.33)** | 573 (2.62) |
| R2 floating point | 108 | 143 (1.32) | 59 (0.54) | 59 (0.54) | 547 (5.05) |
| R3 branches (Collatz + switch) | 450 | 659 (1.47) | **331 (0.74)** | 368 (0.82) | 1,083 (2.41) |
| R4 many-argument calls | 106 | 86 (0.81) | 58 (0.55) | **54 (0.51)** | 537 (5.05) |
| R5 recursion (fib 36) | 78 | 71 (0.91) | 70 (0.89) | **64 (0.82)** | 172 (2.20) |
| R6 globals | 97 | 98 (1.01) | 97 (1.00) | 97 (1.00) | 337 (3.47) |
| R7 mixed (M1 synthetic, 200 procs) | 256 | 122 (0.48) | **111 (0.44)** | 121 (0.47) | 536 (2.10) |
| **Geometric mean ratio** | 1.00 | 0.83 | 0.62 | **0.60** | 3.07 |

**Machine code attributable to the program** (executable `__text` minus an empty program's, so the official runtime is excluded):
- native is smaller than Cranelift on R1 and R6;
- native is 1.2–1.5× larger on R2–R5 and R7;
- both are smaller than official `-o:none`.

**Same OIR at scale** (§16 workloads): native ÷ Cranelift `__text` = 0.64–1.33:

| Workload | Native ÷ Cranelift |
|---|---|
| arith | 0.76 |
| large | 0.88 |
| call | 1.03 |
| small | 1.11 |
| branch | 1.09 |
| float | 1.09 |
| S5 | 1.25 |
| pressure | 1.33 |
| corpus | 0.64 |

The baseline is 2.3–3.9× larger than native.

**Not measured:** stack-depth usage of the executables, and memory behaviour beyond peak RSS. None of the workloads allocates heap memory. Static frame sizes are in §8.

**Trade-off [V].** Faster compilation did **not** come from worse code. Native's runtime is between 23% faster (R1) and 11% slower (R3) than Cranelift's on each workload (geometric mean 3% faster), and both are well ahead of official `-o:none`. Why the official compiler is slower here:
- Official `-o:none` keeps every value in memory (LLVM -O0).
- `-o:minimal` is slower than `-o:none` on R2 and R3. That is an LLVM pass-pipeline effect we did not investigate [Q].

---

## 20. Scalability analysis [V]

**Instruction count.**
- Per-instruction cost is flat or falling from 10k to 1M instructions for every kind. For example, branch 63 → 45 → 37 ns, and large 64 → 41 → 35 ns.
- There is no super-linear behaviour.
- Small sizes cost more per instruction because fixed per-module work (object setup) is amortized over less code.

**Function count.**
- Many small functions cost the most per instruction: about 70 ns at 1M.
- This is per-function overhead:
  - allocating the per-function `Cg` vectors;
  - frame and fixup work;
  - one symbol, one compact-unwind entry and its relocation per function.
- Few large functions cost the least: 35 ns.

**Cranelift's cost** is similar per instruction at all sizes, about 500–1,100 ns. Its per-function cost dominates differently: call and pressure are the most expensive.

**Remaining bottlenecks in native, in order [E, from the phase split and the instruction counts]:**
1. Per-function vector allocations in `func::compile`. About 15 vectors are sized by values and locals; these could be reused across functions.
2. Object writing: up to 18% of native time on small-function workloads (17.2 of 94 ms on small 1M), because of the copies described in §18.
3. Constant materialization: 64-bit constants take up to 4 instructions.

**Scaling with threads.** Not exploited: both backends ran on one thread. Native's per-function independence (§25) makes function-parallel code generation straightforward [E].

---

## 21. Implementation complexity and code size [V]

| Component | Lines (Rust, incl. comments) |
|---|---:|
| `codegen_native` total | **2,639** + 89 test lines |
| … `enc.rs` (encoder + unit tests) | 878 |
| … `func.rs` (selection, register assignment, frames, ABI) | 1,568 |
| … `macho.rs` | 144 |
| `codegen_cranelift` (for comparison: the translation layer only, Cranelift itself is ≈200k lines) | 404 |
| New M2 test infrastructure in `difftest` (`encval`, `oirgen`, `unwind`, `bench`; `abigen` from Stage A) | 2,661 + 531 |

**Complexity [E].**
- The backend is one file per concern: no generic multi-target framework, no tables, no build-time code generation.
- `func.rs` is the hardest part. Its invariants are documented at the top of the file:
  - block-local values;
  - destinations written last;
  - narrow values with unspecified upper bits.
- The test infrastructure is as large as the backend. That is intended: correctness comes from the differential oracles, not from code review alone.

**Engineering time.** Not measured precisely. The backend, encoder validation and test tooling were written in one extended AI-assisted session on 2026-12-13.

**Effort for future features [E]:**

| Feature | Estimate | What it involves |
|---|---|---|
| Aggregates (M3) | Moderate | Mostly OIR and ABI work (HFA, indirect results, `memcpy`-style moves). Shared with Cranelift, which needs the same OIR. In native: stack objects, address-of-local, and block copies, about +1–2k lines. |
| Runtime support (M4) | Moderate | Globals with relocations to other symbols, TLV access (`__thread_vars`), atomics (LSE), and DWARF later. |
| SIMD | Larger | A new register class in the encoder and selector. |
| Additional architectures | Each needs its own encoder (~1k lines), selector and ABI (~2k lines) | OIR, the verifier, the test infrastructure and `macho.rs` (Mach-O only) carry over. |

---

## 22. Remaining correctness risks

1. **Coverage limits of the oracles [E].** Generated programs exercise what the generators produce. Native-specific paths rarely hit include:
   - frames above 4 KiB using the `lsl #12` split (covered by large-frame generator statements, but rarely);
   - very large immediates in every position;
   - functions near the branch-range limit (an explicit error, not a miscompile).
2. **Register-pressure edge cases.** Exhausting the callee-saved pools while values cross calls is covered by the pressure and call workloads and by `oir`. The allocator has no eviction, which keeps the state space small.
3. **ABI.** Only the scalar ABI exists. Aggregates (HFA, indirect results) are untested because they are absent (M3).
4. **Unwind.** FRAME-mode compact unwind is verified with libunwind. There is no DWARF CFI, so debuggers rely on frame records. lldb could not be used: it needs Developer Mode, which was not enabled, by instruction.
5. **Official compiler behaviour.** Where the official compiler has bugs (F1), odinc deliberately differs.

---

## 23. Known limitations

- **Scope:** the M1 scalar subset only; no aggregates, SIMD, TLS or atomics.
- **No DWARF** line tables or variables.
- **Size limits:** branch range ±1 MiB per function; frames under 16 MiB. Both are explicit errors.
- **Code generation:** no instruction scheduling, no global register allocation, no rematerialization beyond constants, no eviction. Larger frames than Cranelift (§8).
- **Peak memory:** holds all machine code until object writing (§18).
- **Cranelift backend:** emits no unwind info (reported by `difftest unwind`). Variadics use the M1 workaround.
- **Measurement:** short benchmark cells have a persistent 9–19% CV (§16.1).

---

## 24. Architectural decisions and deviations

| Decision or deviation | Reason |
|---|---|
| Native compiled straight from OIR, with no machine IR | Single pass and minimal memory traffic. OIR's block-local values make per-block allocation exact. |
| Spill-on-exhaustion without eviction | Simplicity. Its cost is measured in §7. |
| `object` crate for Mach-O serialization | Allowed by the authorization. Serialization only. |
| Encoder policy rejections (2 unpredictable pair forms) | Architecturally unpredictable. Documented. |
| Leaf functions keep a frame record | Unwindability without DWARF. Cost: two instructions. |
| Cranelift given per-phase timers (`compile_with_stats`) | Fair phase comparison. Overhead is 2 timer reads per function. |
| Counting allocator in `difftest` (an `unsafe` exception) | "Bytes allocated" measurement (§11.3). Test tooling only. |
| **Deviation:** coverage-guided fuzzing not done | Needs nightly or extra tools; not approved. Mutational fuzzer extended instead. |
| **Deviation:** no LLVM 22 measurement | The official release bundles LLVM 20.1.8 (M0 DEVIATIONS #15). A source build against the installed `llvm@22` is possible in a scratch copy but was not run, to avoid disturbing the final verification. Offered in §29. |
| **Deviation:** stack-depth and heap behaviour of executables not measured | No practical unprivileged instrument. Static frame sizes reported instead. |
| **Deviation:** e2e workloads limited to S3–S5 | The corpus and generated OIR are covered at backend level (§16.1). |

---

## 25. Future compatibility and optimization implications

**OIR suitability [E].** OIR worked well for a single-pass backend:
- explicit types, ABI extensions and variadic promotion;
- block-local values;
- locals as the only cross-block storage.

The verifier's `Verified` wrapper prevented a whole class of backend-input bugs.

**Block-parameter SSA [R]: not now.** The current local-based form is what makes the single-pass allocator simple, and an optimizing tier (M9) can build SSA from locals itself (mem2reg). Introduce block parameters only if M3+ lowering or an optimizer needs them. If added, keep a "locals form" for the fast tier.

**Incremental compilation (M7) [E].** Each function's machine code depends only on its own OIR and on referenced signatures and symbol indices, and output is deterministic. What is needed is listed in `docs/NATIVE-BACKEND.md` §8:
- symbol-name relocations;
- per-function content hashes;
- splicing object writing.

**Optimizations without redesign [E].** These can be added inside the current structure:
- eviction (spill the value with the furthest next use);
- leaf-function caller-saved homes;
- cross-block forwarding of values in registers for single-predecessor blocks;
- rematerialization;
- per-function vector reuse;
- streaming object writing.

An optimizing tier would be a separate pipeline in front of the same encoder and `macho.rs`.

---

## 26. Gate B assessment

| Criterion (authorization §17) | Assessment |
|---|---|
| Passes the entire supported differential corpus | **Yes** [V] (§12) |
| Passes the randomized ABI matrix | **Yes** [V] (§13) |
| Encodings independently validated | **Yes**: two assemblers, byte for byte, plus negative cases [V] (§14) |
| Known supported-subset miscompilations | **None** [V] |
| Unsupported operations explicitly rejected | **Yes**: limits are explicit errors; there is no silent fallback [V] |
| Faster or slower than Cranelift | **8–22× faster** (geometric mean 12.9×) [V] |
| Throughput per OIR instruction | **35–71 ns at 1M** (465–1,303 CPU instructions) [V] |
| Scaling | Linear in instructions; per-function overhead dominates small functions [V] |
| Primary bottlenecks | Per-function allocations, object-writing copies [E] |
| Memory | 6–15× fewer bytes allocated; peak footprint mixed (0.45–2.1× Cranelift's) [V] |
| Impact on full compilation | S5: odinc build 424 → 202 ms; codegen 58% → 15% of the build; the frontend now dominates [V] |
| Executable performance | Equal to Cranelift (geomean 0.60 vs 0.62 of official `-o:none`) [V] |
| Machine-code size | 0.64–1.33× Cranelift's [V] |
| Excessive spills | Only under high pressure (2× Cranelift's stack traffic) and for locals beyond 10 homes [V] |
| Frames unnecessarily large | Somewhat: 48 vs 32 bytes typical [V] |
| Calling conventions efficient | Arguments are computed directly into ABI registers; R4 (calls) is the fastest of all compilers [V] |
| Original code required | 2.6k lines backend + 3.2k lines testing [V] |
| Maintainability | Small, documented, no `unsafe`, one serialization dependency [E] |
| Future work difficulty | Aggregates and runtime moderate; SIMD and new architectures larger (§21) [E] |
| OIR suitable | Yes, for now (§25) [E] |
| Supports incremental compilation | Structurally yes; not implemented [E] |
| Keep Cranelift temporarily | Yes, as a second, independent code generator for differential testing until native reaches M6 parity [R] |
| Viable eventual default | **Yes** [R] (§27) |

**Aspirational targets (§12 of the authorization):**
- the 2× Cranelift target and the 5× exceptional result are **exceeded** in every workload;
- the long-term 10× vs LLVM and 3× end-to-end targets were **not measured as defined**. There is no equal-work LLVM comparison, and odinc's language coverage differs. They are not claimed.

---

## 27. Recommended backend decision [R]

**Adopt the original native backend as the intended long-term default code generator for development builds**, continuing as planned in M6. Reasons:
- It is correct on everything we can express.
- It is an order of magnitude faster than Cranelift, using an order of magnitude fewer CPU instructions.
- Its generated code is as fast as Cranelift's.
- It is small enough to own.

**Conditions:**
1. Cranelift stays available (not default-off) as an independent differential oracle until native passes M6's feature-parity gate. It remains deletable at any time (D2a).
2. Before native becomes the default for real users:
   - streaming object writing (peak memory);
   - eviction-based spilling (pressure);
   - branch relaxation (size limit).

   Each is small and local [E].
3. Correctness gating stays as in M2: every new OIR feature needs interpreter + Cranelift + native differential coverage and encoder validation for every new instruction form.

**Negative indicators considered.** The spill quality under pressure and the peak-memory result are real weaknesses. Neither undermines the decision: both have local remedies, and neither affects correctness.

---

## 28. Recommended M3 prerequisites and priorities [R]

1. **Frontend performance before scale.** On S5, parse + check + lower (126 ms) is now about 4× native code generation. Our parse + check is ≈109 ms here (M1 baseline: ≈103 ms), still slower than the official compiler's ≈64 ms. This is documented, not optimized, per §13. Recommended changes before or with M3:
   - **Arena-based syntax storage:** AST nodes in per-file arenas with `u32` ids instead of `Box`/`Vec` trees. This removes the recursive `Drop` and most allocations.
   - **Interned `TypeId`s** (hash-consed) before aggregates arrive. Struct, array and slice types otherwise multiply comparisons and clones.
   - **Separate resolution, checking and constant evaluation passes.** Today's checker interleaves them. M3's declarations need order-independent resolution (as upstream's placeholders) and a cached constant evaluator.
   - **Compact semantic results:** per-node side tables indexed by id, instead of annotations on the AST.
   - **OIR memory:** currently roughly 70 bytes per instruction (process peak with OIR only: 91 MB for 1.34M instructions) (an `InstKind` enum with `Vec` arguments). Use a flat instruction array with argument lists in a side buffer. This matters for incremental caching (M7) and for whole-program memory.
2. **OIR for aggregates**, designed once for both backends:
   - stack objects with explicit size and alignment;
   - address-of-local;
   - load/store with offsets;
   - block copy/zero;
   - an ABI-lowering layer (HFA, indirect results) in a shared `abi` module, ported from `llvm_abi.cpp`.
3. **Native backend, first improvements:** streaming object writing; per-function vector reuse; eviction. All three are measurable with the existing `difftest bench`.
4. **Generators first.** Extend `progen`, `abigen` and `oirgen` to aggregates before implementing them, as was done in M2.

---

## 29. Decisions requiring your approval

1. **Gate B:** accept the recommendation in §27 (native as the intended long-term default; Cranelift kept temporarily as an oracle).
2. **Git checkpoint:** create a local commit of the current state (nothing has been committed). Recovery archives exist in `work/checkpoints/`.
3. **M3 authorization and scope**, including whether the frontend changes in §28.1 belong in M3 or in a separate milestone.
4. **Optional, small:** an LLVM 22 reference measurement, building the pinned upstream from source against the installed `llvm@22`, in a scratch copy under `work/`.
5. **Optional:** allow nightly Rust (cargo-fuzz) for coverage-guided fuzzing.
6. **Still open from earlier:** license (D5) and naming (D6).

---

## 30. Reproduction commands and raw evidence

See `m2/README.md`.

| Evidence | Location |
|---|---|
| Full verification script and logs | `bash m2/verify.sh` → `m2/results/verification/*.log`, `m2/results/verification.log` |
| Benchmarks | `python3 -I m2/bench/bench.py` (+ `retry`) → `m2/results/summary.json`, `raw/*.json` (one file per measurement, retries included), `bench.log`, `retry.log` |
| Tables used in this report | `m2/results/tables.md` (`m2/bench/tables.py`) |
| Code statistics | `m2/results/codestats.md`, `raw/codestats.json` (`m2/bench/codestats.py`) |
| Benchmark objects and executables | `work/m2bench/` |

**Seeds:**
- gen 2026; abi 77; oir 99; enc 1, 2, 3; fuzz 77; benchmark workloads 1.

**Environment:**
- macOS 27.2.1 (26B131), Apple M2, 8 GB, AC power, no thermal warnings;
- rustc 1.100.1; Apple clang 21.0.0; ld-27106.1;
- official Odin dev-2026-12-nightly:709b1cf (bundled LLVM 20.1.8);
- llvm-mc 22.1.8 (Homebrew `llvm@22`, test only); hyperfine 2.0.0.

**Documentation:**
- `docs/NATIVE-BACKEND.md` (architecture, ABI, register allocation, frames, Mach-O, limitations);
- `docs/M2-PROGRESS.md` (stage log);
- `docs/PROVENANCE.md` (dependencies and sources of knowledge).
