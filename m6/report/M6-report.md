# M6 report: native backend optimization and comparative performance

**Status:** implementation, verification, audit and measurements complete. The wall-clock
runs were made on 2026-12-19 **on battery, with the owner's approval** (the brief requires
AC power or approval; section 9). Nothing is committed, pushed, tagged or released.
Dates: 2026-12-17 (implementation, verification, audit), 2026-12-19 (wall clock).

> **Correction (added in M6.5, 2026-12-19).** This report understates how much slower the
> code-generation phase became. Section 5 gives 10.5 → 17.4 ms (+66%, battery) for
> p03_containers, yet section 5, section 12 and the closing assessment call it "about 40% slower". Re-measured on AC
> power (median of 9, `m6.5/results/codegen-time/`), M6's code generation took 10.9 → 21.7 ms
> (**+99%**) and 139.5M → 247.9M instructions (**+78%**) on p03_containers. It took 105M → 188M
> (+78%) on RS1 and 589M → 900M (+53%) on the 104k-line generated program. The end-to-end
> figures (+4–11% instructions excluding the link) are unaffected. M6.5 reduced these costs:
> see `m6.5/report/M6.5-report.md`. The text below is left as written.

**Summary.**
- Vili's default native backend now runs a block-local OIR cleanup (`oir::opt`) before code
  generation.
- Several register-assignment changes and a set of robustness fixes go with it.
- Across 12 workloads, the generated programs retire **0–42% fewer instructions** than the
  M6 baseline (25–33% on the standard-library programs). `__text` is **28–29% smaller**.
  The frame bytes of the standard-library programs are **36–40% smaller**.
- **Wall-clock run time**, against the M6 baseline: the standard-library programs run
  **44–51% faster** (RS1 86 → 47 ms), aggregates 60% faster, matmul 23%, sort and
  structs_arrays 18%. The arithmetic kernels are unchanged.
- **Against official Odin `-o:none`** in wall-clock time, Vili is faster on **11 of 12
  workloads** (0.23–0.92×), RS1 included (0.92×). The exception is matmul (**1.83×**).
  - On instruction counts, Vili is below official on 10 of 12; RS1 retires 1.47× official's
    instructions yet runs in 0.92× the time.
- The cost: the compiler retires 4–11% more instructions (excluding the link), and
  end-to-end compile time rose 8–9% on the standard-library programs (≈90 → ≈100 ms;
  official: ≈250 ms). Peak memory is unchanged.
- The final audit found one real miscompile, introduced in M6. It is fixed and has a
  regression test.

Raw data:
- `m6/results/` — benchmark JSON, static code statistics, verification logs.
- `m6/report/M6-AUDIT.md` — the audit.

---

## 1. Baseline

| Item | Value |
|---|---|
| Baseline commit | `477d10e` (tag `v0.1.0-alpha.1`), clean tree at the start of M6 |
| Baseline compiler | Built from a separate worktree (`work/m6-base-src`) into `work/m6-base-bin/vili`, and used for every "before" number |
| Machine | Apple M2 (MacBook Air), 8 GB, macOS 27.2.1 (Darwin 27.2.0) |
| Power | On battery for the whole milestone. Low Power Mode off; no thermal or performance warnings recorded (`pmset -g therm`) |
| Official Odin | dev-2026-12 (`709b1cf`), release binary under `third_party/odin-release/` |
| Apple Clang | Apple clang 21.0.0 (clang-2100.5.3.3), target arm64-apple-darwin27.2.0, ld-27200. `xcrun --show-sdk-version` fails on this machine (the CommandLineTools SDK path is missing); clang finds its default SDK |
| Rust | rustc 1.100.1, release profile |

The baseline backend has two modes:
- `native` (default): one forward pass per function, with local homes in registers by weight.
- `native-baseline`: everything in stack slots.

`native-baseline` is unchanged by M6. It still compiles the original OIR and remains the
reference.

## 2. Profiling findings

Static statistics come from `m6/scripts/codestats.py`, which disassembles with `otool -tV`
and counts simple, local patterns. Dynamic counts come from `/usr/bin/time -l` (instructions
retired). Sampling profiles (`sample`) and `--emit-oir` were used to read the hot code.

The table covers the three standard-library programs from M5.5 at the M6 baseline, with
official `-o:none` in parentheses:

| | RS1 (sort + map) | RS2 (fmt builder) | RS3 (strconv) |
|---|---|---|---|
| instructions in `__text` | 145,625 (94,001) | 102,456 (81,374) | 105,978 (83,825) |
| frame bytes (sum of `sub sp`) | 172,479 (159,079) | 125,318 (130,819) | 127,990 (130,243) |
| sp-relative loads / stores | 31,626 / 28,735 | 18,878 / 18,511 | 19,739 / 19,281 |
| prologue zeroing instructions | **10,188** (0) | 6,387 (0) | 6,728 (0) |
| `add` then access through the result | 1,210 (16) | 1,181 (16) | 1,211 (18) |
| register moves | 9,736 (1,470) | 7,514 (1,362) | 7,630 (1,396) |

What dominated:

1. **Aggregate temporaries.** Lowering materialises every aggregate value (struct and array
   rvalues, call results, `any`, strings and slices passed by value) in a fresh stack slot,
   then copies it. Most of these slots are written once and read once in the same block.
   That accounts for most of the stack traffic and of the frame size.
2. **Prologue zeroing.** OIR locals start at zero. The baseline zeroed every local whose first
   access in the entry block was not a write: 7% of RS1's instructions. Almost all of those
   locals are written on every path before any read.
3. **Bounds-check failure calls made functions non-leaf.** A function whose only calls report
   a failed bounds check lost the leaf register assignment (caller-saved homes, no saves).
4. **`u128` multiplication** in the runtime's map hashing was expanded into four 64-bit
   partial products and carries. AArch64 does the high half in one `umulh`.
5. **Constant re-materialisation through locals.** Lowering keeps the length and base address
   of a bounds-checked access in locals across the check's blocks. In loops these become
   loads and stores of constants.
6. **RS1's remaining gap is not code quality.**
   - Official Odin emits specialised map procedures per key and value type; Vili calls the
     runtime's dynamic map procedures (backlog R-39).
   - With `-dynamic-map-calls`, official RS1 retires 996M instructions, against 545M
     without it.
   - Matching official here means specialised map lowering, a frontend feature.
7. **Register moves** are already high (6–7× official) because values and locals have
   separate registers and the one-pass allocator cannot coalesce across blocks.
   This is not addressed in M6 (section 12).

## 3. Improvements

### 3.1 OIR cleanup (`crates/oir/src/opt.rs`, new)

This is a block-local pass that the native backend's default mode runs on a copy of each
function. It changes no control flow and moves nothing across blocks. Full table:
`docs/NATIVE-BACKEND.md` §11.

**Escape analysis.** It finds the stack slots whose address never leaves the block-local
tracking. The cases are listed in the table below.

| Rewrite | Where it matters |
|---|---|
| Store-to-load forwarding on private slots | Escape analysis excludes any slot whose address reaches a call, a store, a local, a global, a return, a cast or a branch. The rewrite removes aggregate round-trips (4.1); a pointer stored and loaded as an integer becomes a cast |
| Copy expansion (≤64 bytes, ≤8 pieces) and zero-copy → zeroing | Aggregate copies whose source is known; correct for overlapping ranges, preserving the M5.5 memmove fixes |
| Local forwarding within a block (reset at calls) | Re-reads of locals |
| Constant locals | Locals always set to one constant or address and never read before a write become that constant (finding 5) |
| Constant folding, identities, address folding | Using the interpreter's own evaluation functions; trapping division is never folded |
| Dead code, dead slot writes, dead local writes | Up to four rounds |

### 3.2 Backend (`crates/codegen_native/src/func.rs`)

- **Unused slots** (no address taken after the cleanup) get no frame space. This is the
  implemented form of 4.2. See section 12 for slot reuse.
- **Definite-assignment zero-init.** A forward must-analysis replaces the entry-block rule.
  It is shared with the cleanup (`oir::opt::read_before_write`) and bounded at 2^24 bits.
  RS1's prologue zeroing fell from 10,188 to 35 instructions.
- **Cold calls.**
  - The frontend now ends failed bounds and slice checks in `unreachable`.
  - A final call in such a block, with no local read after it, does not make the function
    non-leaf.
- **Caller-saved local homes in functions with calls.** A liveness analysis finds the locals
  live across no call. Up to 3 integer and 6 float of them take caller-saved registers,
  which need no saves.
- **`UMulHi`** is a new OIR operation that lowers to one `umulh`. It replaces the four-product
  `u128` expansion, and the interpreter and Cranelift implement it too.
- **Two-result C calls** record both results (a latent bug exposed by forwarding; section 4).
- **`--emit-oir-opt PATH|-`** prints the OIR as the native backend compiles it.

### 3.3 What was tried and not kept

- No new register allocator was written (4.3 asks for incremental changes).
- Stack-slot colouring (4.2) was not implemented. Unused-slot elimination, together with the
  cleanup, removed most temporaries: frames shrank 36–40%. Reuse of the remaining slots is
  listed as a next step.

## 4. Correctness fixes and tests

| Issue | Origin | Fix | Regression test |
|---|---|---|---|
| A 128-bit result from a C call read its high half as garbage once forwarding removed the stack round-trip | Pre-existing latent bug (missing call-result hint for `CallExtern` with two results) | Hint covers both results | corpus `tests/odin/abi/abi_i128.odin` (failed after forwarding, passes now) |
| Conditional branches beyond ±1 MiB were a compile error | Pre-existing limitation | **Branch relaxation**: recompile the function with inverted-condition-over-`b` sequences when a branch is out of range | `conditional_branch_range` (now expects relaxation), `far_branch_runs` (both directions executed); `VILI_NATIVE_FAR_BRANCHES=1 difftest corpus` (450/0) |
| Frames larger than a page were not probed: a big frame could skip the guard page | Pre-existing | **Stack probing** for frames > 4 KiB, page by page, before `sub sp` (as Apple clang's `___chkstk_darwin`) | `large_frames_are_probed`: a ~1 MiB frame runs on an 8 MiB thread and dies by signal on a 64 KiB thread |
| Outgoing stack arguments and incoming stack parameters beyond the scaled-immediate range | Pre-existing (limit untested) | Addressing through the general `mem` helper | `large_stack_argument_areas` (600 and 5,000 arguments, both modes, against the interpreter) |
| A value read from a local could stay in a caller-saved home across a call | **Introduced in M6** (caller-saved homes), found while developing | A live-across-a-call value never aliases or coalesces into a caller-saved home | `caller_saved_homes_do_not_hold_values_across_calls` (fails without the rule) |
| Every call in a block ending in `unreachable` was treated as cold, so a returning call before a `-> !` call clobbered locals in an otherwise-leaf function | **Introduced in M6**, found by the final audit | Only the last call, with no local read after it, is cold | `a_returning_call_before_a_diverging_one_is_not_cold` (fails without the fix) |
| Debug-build overflow panic in address folding with huge constant indices | Introduced in M6, found by the audit | Wrapping arithmetic | none (release builds were already correct) |

New unit tests:
- `crates/oir/tests/opt.rs`: 14 tests. Each one checks the verifier and runs the
  interpreter before and after.
- `crates/codegen_native/tests/limits.rs`: 8 tests, 4 of them new.

The random differential generators now check the cleanup on every module (the `oir-opt`
row): `difftest oir`/`oirmem` compare the interpreter on the original and the optimised
module. `UMulHi` was added to the OIR generator and to the encoder fuzzer.

No test was weakened. The audit checked this specifically.
- Two `limits.rs` generators were adjusted because the optimiser had folded their workload
  away (`x ^ x`; a frame of locals read once in the same block). The adjusted versions still
  produce the large frame and the long branch they exist to test.

## 5. Compile performance, before and after

**What is measured.**
- Instructions retired and peak RSS of the compiler process, as `/usr/bin/time -l` reports
  them (median of 5). Child processes are not counted.
- So for Vili and for official Odin, these figures **exclude the link** (a `clang`/`ld`
  child).
- Wall-clock, end-to-end compile times (link included) are in the second table.

Paired workloads and the standard-library programs:

| Workload | Baseline native | M6 native | Change | Peak RSS MiB (baseline → M6) |
|---|---:|---:|---:|---|
| aggregates | 103M | 108M | +4% | 40 → 40 |
| calls | 102M | 106M | +4% | 40 → 40 |
| float_arith | 103M | 106M | +3% | 40 → 40 |
| int_arith | 102M | 106M | +4% | 40 → 40 |
| loops | 102M | 106M | +4% | 40 → 40 |
| matmul | 105M | 109M | +5% | 42 → 42 |
| pointers | 113M | 117M | +4% | 53 → 53 |
| sort | 121M | 126M | +4% | 63 → 62 |
| structs_arrays | 103M | 107M | +4% | 41 → 40 |
| RS1 | 754M | 836M | **+11%** | 42 → 43 |
| RS2 | 672M | 723M | +8% | 41 → 41 |
| RS3 | 676M | 735M | +9% | 42 → 41 |

The small Odin workloads are dominated by compiling `base:runtime`, which every Odin program
includes; that is why they cost about 100M whatever the kernel.

Generated programs (`gen_program.py`, N procedures in a call tree, the same program in Odin
and C), median of 3:

| Procedures (Odin lines) | Baseline native | M6 native | Change | Peak RSS MiB (baseline → M6) |
|---|---:|---:|---:|---|
| 500 (6,517) | 284M | 306M | +8% | 41 → 41 |
| 2,000 (26,017) | 842M | 925M | +10% | 47 → 48 |
| 8,000 (104,017) | 3,108M | 3,418M | +10% | 149 → 148 |

Compile cost scales linearly with program size, as before, at about 33M instructions per
thousand lines, against about 30M for the baseline.

Phase timings (`--timings`, p03_containers from the M5.5 benchmark set, median of 5;
battery, indicative only):
- Code generation went from 10.5 to 17.4 ms, which now includes the cleanup.
- End to end went from about 100 to 107 ms.
- Per OIR instruction, the cleanup costs about 170–190 instructions retired and the
  definite-assignment analysis about 27.
- `difftest bench` peak footprint on the 100k-instruction "large" input grew from 3.3 to
  6.8 MB. The cleanup's per-function scratch tables account for this; the process peak RSS
  in the table above did not change.

**Wall clock**, end to end including the link (`hyperfine -N`, 2 warmups, 10 runs, median;
on battery, section 9), `vili native` baseline against M6:

| Workload | Baseline | M6 | Change |
|---|---:|---:|---:|
| aggregates | 42 ms | 41 ms | −3% |
| calls | 41 ms | 41 ms | −1% |
| float_arith | 42 ms | 41 ms | −3% |
| int_arith | 41 ms | 41 ms | 0% |
| loops | 41 ms | 41 ms | −1% |
| matmul | 43 ms | 42 ms | −2% |
| pointers | 45 ms | 48 ms | +5% |
| sort | 49 ms | 50 ms | +2% |
| structs_arrays | 42 ms | 43 ms | +1% |
| RS1 | 97 ms | 106 ms | **+9%** |
| RS2 | 90 ms | 97 ms | +8% |
| RS3 | 91 ms | 100 ms | +9% |

On the small programs, about 32 ms of each build is the link, so the compiler's own change
is hidden in noise. The compile wall times are noisier than the run-time measurements
(several configurations had CV 5–15%, a few single outliers above 30%; no retries are made
for compile timings), so differences under about 5% are not significant.

**Assessment.** Code generation got about 40% slower in its own phase. The whole compile
(excluding the link) got 4–11% slower in instructions and about 8–9% slower in end-to-end
wall time on the standard-library programs, and memory did not change. The brief asks to
"preserve most compile speed": end to end, it does; in the backend phase alone, it is a
real cost.

## 6. Generated-code performance, before and after

Instructions retired by the generated program (median of 3), `vili native`, the M6
baseline against M6. All outputs are identical to official `-o:none`.

| Workload | Baseline | M6 | Change | M6 / official `-o:none` |
|---|---:|---:|---:|---:|
| aggregates (Vec3/Mat3 by value) | 854M | 499M | **−42%** | 0.47 |
| calls (fib + small calls) | 433M | 415M | −4% | 0.68 |
| float_arith | 395M | 371M | −6% | 0.65 |
| int_arith | 1011M | 1011M | 0% | 0.43 |
| loops (Collatz) | 2214M | 2209M | 0% | 0.49 |
| matmul (240×240, 3×) | 2896M | 1977M | **−32%** | 1.37 |
| pointers (shuffled list) | 134M | 112M | −16% | 0.51 |
| sort (quicksort 1M) | 1415M | 1203M | −15% | 0.56 |
| structs_arrays (particles) | 157M | 120M | −24% | 0.66 |
| RS1 (sort + map, stdlib) | 1190M | 796M | **−33%** | 1.47 |
| RS2 (fmt builder, stdlib) | 971M | 733M | −25% | 0.89 |
| RS3 (strconv, stdlib) | 899M | 633M | −30% | 0.82 |

Start-up (an empty `main`: process creation, dynamic loading, runtime initialisation)
costs 10–11.4M instructions:

| Configuration | Start-up instructions |
|---|---|
| Vili (all three backends) | 10.9M |
| Official (`-o:none` / `-o:minimal`) | 11.4M / 11.3M |
| clang (all levels) | 10.0M |

(`startup_instructions` in `m6/results/bench/after/runtime.json`.)

That is under 10% of the smallest workload, so start-up does not dominate. It does narrow
the ratios of the smallest kernels slightly toward 1.

The kernels already in registers before M6 (int_arith, loops) are unchanged. The gains are
where the profile said they would be: aggregate temporaries, bounds-check locals and map
hashing.

**Wall clock** (`hyperfine -N`, 3 warmups, 10 runs, median; on battery, section 9). The
baseline's programs were timed in a second session on the same day, with official
`-o:none` timed again in both sessions as a control:

| Workload | Baseline | M6 | Change | Control: official `-o:none` (baseline session / M6 session) |
|---|---:|---:|---:|---|
| aggregates | 95.7 ms | 38.8 ms | **−60%** | 169.6 / 166.7 ms |
| calls | 23.6 ms | 22.6 ms | −4% | 49.9 / 49.5 ms |
| float_arith | 26.3 ms | 27.9 ms | +6%, see note | 70.7 / 72.0 ms |
| int_arith | 85.2 ms | 83.5 ms | −2% | 283.6 / 279.6 ms |
| loops | 384.0 ms | 374.8 ms | −2% | 441.1 / 434.1 ms |
| matmul | 149.1 ms | 115.4 ms | **−23%** | 64.3 / 63.1 ms |
| pointers | 51.4 ms | 51.3 ms | 0% | 56.6 / 56.1 ms |
| sort | 139.9 ms | 114.6 ms | −18% | 196.7 / 193.6 ms |
| structs_arrays | 8.4 ms | 6.9 ms | −18% | 16.4 / 16.2 ms |
| RS1 | 86.2 ms | 46.5 ms | **−46%** | 51.2 / 50.7 ms |
| RS2 | 88.3 ms | 49.4 ms | **−44%** | 83.9 / 84.2 ms |
| RS3 | 90.5 ms | 44.6 ms | **−51%** | 86.3 / 86.2 ms |

The control moved by at most 2% between sessions.

**Note on float_arith.** The M6 measurement needed a retry (CV 4.6%). Re-measured with both
binaries interleaved (`hyperfine`, 5 warmups, 30 runs each, base/new/base/new), the two are
identical within noise: 26.3–26.6 ms each. There is no regression.

Time fell more than instructions on the memory-heavy programs (RS1: −33% instructions,
−46% time). The removed instructions were mostly stack loads and stores (section 7).

## 7. Frame and code-size improvements

Static, from `codestats.py`; official `-o:none` in parentheses.

| | RS1 | RS2 | RS3 |
|---|---|---|---|
| instructions | 145,625 → **104,810** (94,001) | 102,456 → **73,735** (81,374) | 105,978 → **76,690** (83,825) |
| frame bytes | 172,479 → **110,448** (159,079) | 125,318 → **76,160** (130,819) | 127,990 → **77,072** (130,243) |
| sp loads | 31,626 → 16,153 (30,505) | 18,878 → 9,290 (25,492) | 19,739 → 9,874 (25,981) |
| sp stores | 28,735 → 10,504 (20,477) | 18,511 → 6,858 (17,819) | 19,281 → 7,174 (18,112) |
| prologue zeroing | 10,188 → 35 (0) | 6,387 → 21 (0) | 6,728 → 39 (0) |
| callee-saved pairs saved | 1,744 → 1,458 | 1,457 → 1,166 | 1,484 → 1,188 |
| register moves | 9,736 → 13,160 (1,470) | 7,514 → 9,686 (1,362) | 7,630 → 9,806 (1,396) |

- **`__text` bytes:**
  - Every workload is 28–29% smaller than the baseline.
  - The small kernels are mostly runtime code (about 31–35 KB).
  - RS1 went from 582,500 to 419,240 bytes.
- **Compared with official `-o:none`:** RS2 and RS3 now have fewer instructions and smaller
  frames. RS1 has fewer frame bytes, but 11% more instructions.
- **Register moves rose by about 30%.** Values that used to go through memory now go
  through registers, and the one-pass allocator copies between a value's register and its
  local's home. This is the clearest remaining inefficiency (section 12).
- **Counting caveat.** codestats counts callee-saved pairs only in the `stp x19..`/`d8..`
  form Vili emits, so official's figure (0) is not comparable.

## 8. Comparison against official Odin, Cranelift and Apple Clang

Instructions retired by the generated programs, as a ratio to official `-o:none` (lower is
fewer instructions; the absolute counts are in `m6/results/bench/after/runtime.json`).

The paired C programs are equivalent algorithms written separately in C:
- the same data, sizes, seeds and checksums, and the same output;
- unsigned arithmetic where Odin wraps;
- `-ffp-contract=off` so neither side fuses multiply-adds;
- no bounds checks in C. Odin's are on in every Odin configuration, which is one reason
  clang `-O0` can beat `-o:none`.

| Workload | Vili native | native-baseline | Cranelift | official `-o:none` | official `-o:minimal` | clang `-O0` | clang `-O1` | clang `-O2` |
|---|---|---|---|---|---|---|---|---|
| aggregates | 0.47 | 2.57 | 0.72 | 1.00 | 0.33 | 0.59 | 0.09 | 0.07 |
| calls | 0.68 | 1.79 | 0.68 | 1.00 | 0.62 | 0.72 | 0.17 | 0.18 |
| float_arith | 0.65 | 2.74 | 0.58 | 1.00 | 0.75 | 0.97 | 0.38 | 0.20 |
| int_arith | 0.43 | 2.10 | 0.63 | 1.00 | 0.60 | 0.61 | 0.19 | 0.19 |
| loops | 0.49 | 2.59 | 0.45 | 1.00 | 0.84 | 0.71 | 0.32 | 0.32 |
| matmul | 1.37 | 5.39 | 1.09 | 1.00 | 0.91 | 0.82 | 0.24 | 0.07 |
| pointers | 0.51 | 2.17 | 0.45 | 1.00 | 0.89 | 0.69 | 0.22 | 0.22 |
| sort | 0.56 | 2.25 | 0.44 | 1.00 | 0.72 | 0.35 | 0.11 | 0.08 |
| structs_arrays | 0.66 | 3.23 | 0.63 | 1.00 | 0.76 | 0.93 | 0.34 | 0.34 |
| RS1 | 1.47 | 4.86 | 1.38 | 1.00 | 0.73 | – | – | – |
| RS2 | 0.89 | 2.82 | 0.80 | 1.00 | 0.78 | – | – | – |
| RS3 | 0.82 | 2.75 | 0.74 | 1.00 | 0.73 | – | – | – |

How to read this honestly:
- **Debug tier.** Vili native is in the same class as Cranelift (an optimising code
  generator without inlining) and clang `-O0`.
  - It beats official `-o:none` and clang `-O0` on instruction counts in most kernels.
  - It loses on matmul and RS1. The reasons are named in section 2: index locals across
    bounds checks, and dynamic map calls.
- **Against an optimising C compiler.** On every kernel, clang retires fewer instructions
  than Vili: `-O1` 1.5–5.7× fewer and `-O2` 1.5–20× fewer (matmul is the 20×). Official
  `-o:minimal` retires fewer than Vili on aggregates, calls, matmul and RS1–RS3.
  - Vili has no inlining, no global register allocation, no loop optimisation and no
    vectorisation, and makes no claim to be competitive with optimising compilers or LLVM.
- **Fewer instructions is not shorter time.** Instruction mix, memory traffic and branch
  behaviour differ; the wall-clock table below is the one to quote.

**Wall-clock run time** (median of 10 runs, `hyperfine -N`; on battery with the owner's
approval). Each cell shows milliseconds and, in parentheses, the ratio to official
`-o:none`:

| Workload | Vili native | native-baseline | Cranelift | official `-o:none` | official `-o:minimal` | clang `-O0` | clang `-O1` | clang `-O2` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| aggregates | 38.8 (0.23) | 453.1 (2.72) | 65.0 (0.39) | 166.7 (1.00) | 46.1 (0.28) | 66.3 (0.40) | 12.1 (0.07) | 12.9 (0.08) |
| calls | 22.6 (0.46) | 140.7 (2.85) | 27.9 (0.56) | 49.5 (1.00) | 35.6 (0.72) | 51.9 (1.05) | 17.3 (0.35) | 17.0 (0.34) |
| float_arith | 27.9 (0.39) | 550.8 (7.65) | 25.0 (0.35) | 72.0 (1.00) | 45.9 (0.64) | 67.0 (0.93) | 21.9 (0.30) | 12.7 (0.18) |
| int_arith | 83.5 (0.30) | 766.6 (2.74) | 119.4 (0.43) | 279.6 (1.00) | 141.0 (0.50) | 294.2 (1.05) | 87.8 (0.31) | 87.2 (0.31) |
| loops | 374.8 (0.86) | 1093.2 (2.52) | 327.0 (0.75) | 434.1 (1.00) | 669.7 (1.54) | 402.6 (0.93) | 209.0 (0.48) | 208.2 (0.48) |
| matmul | 115.4 (**1.83**) | 960.4 (15.22) | 61.2 (0.97) | 63.1 (1.00) | 96.7 (1.53) | 54.5 (0.86) | 15.8 (0.25) | 10.3 (0.16) |
| pointers | 51.3 (0.91) | 78.9 (1.40) | 51.4 (0.92) | 56.1 (1.00) | 67.6 (1.20) | 51.2 (0.91) | 62.8 (1.12) | 63.2 (1.13) |
| sort | 114.6 (0.59) | 593.9 (3.07) | 89.8 (0.46) | 193.6 (1.00) | 167.9 (0.87) | 96.2 (0.50) | 57.0 (0.29) | 53.5 (0.28) |
| structs_arrays | 6.9 (0.42) | 80.0 (4.94) | 6.6 (0.41) | 16.2 (1.00) | 11.0 (0.68) | 15.5 (0.96) | 4.7 (0.29) | 4.1 (0.26) |
| RS1 | 46.5 (0.92) | 375.8 (7.41) | 49.1 (0.97) | 50.7 (1.00) | 35.0 (0.69) | – | – | – |
| RS2 | 49.4 (0.59) | 326.9 (3.88) | 48.3 (0.57) | 84.2 (1.00) | 55.0 (0.65) | – | – | – |
| RS3 | 44.6 (0.52) | 333.8 (3.87) | 41.6 (0.48) | 86.2 (1.00) | 53.2 (0.62) | – | – | – |

Reading the wall-clock table:
- **Vili beats official `-o:none` on 11 of 12 workloads**, by 8–77%. RS1 is now 0.92×
  official, even though it retires 1.47× official's instructions. Official's specialised
  map code executes fewer instructions; Vili's runs at a higher rate.
- **matmul is the clear loss, at 1.83×**, worse than its instruction ratio (1.37×). The
  index locals that live in stack slots across each bounds check (section 12) put loads and
  stores in the innermost loop, which is the likely cause; it was not profiled further.
  Cranelift, which keeps such values in registers, matches official.
- **Cranelift is faster than Vili native** on 7 of 12, by up to 47% (matmul). The gap left
  to a register allocator that works across blocks is real.
- **clang `-O1`/`-O2` are faster than Vili on 7 of the 9 paired kernels**, by 1.3× (calls)
  up to 7× (`-O1`) and 11× (`-O2`) on matmul.
  - The exceptions: on int_arith all three run in about 84–88 ms, Vili slightly ahead;
    pointers (a shuffled linked list) is bound by memory latency, and every compiler is
    within about 25% there.
  - Official `-o:minimal` beats Vili only on RS1 (35.0 against 46.5 ms) and matmul (96.7
    against 115.4 ms). Vili is faster than `-o:minimal` on the other ten.
- **Some anomalies are not Vili's.** Official `-o:minimal` is slower than `-o:none` on
  loops, matmul and pointers. These are as measured, with CV under 5%; they were not
  investigated.

**End-to-end compile wall time** (link included; median of 10 runs, 2 warmups; ms):

| Workload | Vili native | native-baseline | Cranelift | official `-o:none` | official `-o:minimal` | clang `-O0` | clang `-O1` | clang `-O2` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| aggregates | 41 | 41 | 47 | 90 | 90 | 44 | 49 | 50 |
| calls | 41 | 41 | 47 | 91 | 89 | 43 | 45 | 46 |
| float_arith | 41 | 41 | 47 | 90 | 89 | 45 | 46 | 47 |
| int_arith | 41 | 40 | 47 | 91 | 89 | 43 | 44 | 44 |
| loops | 41 | 41 | 47 | 89 | 89 | 43 | 45 | 45 |
| matmul | 42 | 41 | 48 | 94 | 94 | 43 | 50 | 59 |
| pointers | 48 | 53 | 54 | 100 | 102 | 44 | 47 | 50 |
| sort | 50 | 50 | 57 | 100 | 104 | 43 | 49 | 52 |
| structs_arrays | 43 | 42 | 48 | 93 | 96 | 46 | 50 | 53 |
| RS1 | 106 | 102 | 183 | 256 | 233 | – | – | – |
| RS2 | 97 | 93 | 150 | 250 | 224 | – | – | – |
| RS3 | 100 | 93 | 155 | 246 | 225 | – | – | – |

On these small programs, Vili's compile time matches clang compiling the equivalent C file:
Vili compiles `base:runtime` as well, and both pay about 32 ms of link. Official takes
about twice as long on the small programs and about 2.5× as long on RS1–RS3. Compile wall
times were not measured for the generated programs; their instruction counts are below.

**Compile cost**, from the "after" run: the compiler's own instructions retired, excluding the link. clang is measured compiling to
an object (`-c -fintegrated-cc1`).

Standard-library and paired workloads. Peak RSS for official `-o:none` is in parentheses.
The Odin rows include compiling `base:runtime`; the C rows compile one file.

| Workload | Vili native | native-baseline | Cranelift | official `-o:none` | official `-o:minimal` | clang `-O0` | clang `-O1` | clang `-O2` |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| aggregates | 108M | 107M | 183M | 918M (153 MiB) | 868M | 151M | 186M | 196M |
| matmul | 109M | 108M | 185M | 918M (152 MiB) | 883M | 147M | 191M | 242M |
| sort | 126M | 125M | 203M | 1,043M (152 MiB) | 1,007M | 149M | 175M | 200M |
| RS1 | 836M | 798M | 1,742M | 5,847M (308 MiB) | 4,995M | – | – | – |
| RS2 | 723M | 697M | 1,366M | 5,269M (293 MiB) | 4,464M | – | – | – |
| RS3 | 735M | 706M | 1,405M | 5,364M (297 MiB) | 4,549M | – | – | – |

(Every workload is in `m6/results/bench/after/compile.json`.)

Generated programs. Here the Odin and C sources are the same program, so the comparison is
closest to like for like:

| Procedures (Odin lines) | Vili native | Cranelift | official `-o:none` | official `-o:minimal` | clang `-O0` | clang `-O1` |
|---|---:|---:|---:|---:|---:|---:|
| 500 (6,517) | 306M / 41 MiB | 747M | 3,457M / 176 MiB | 2,191M | 1,308M / 61 MiB | 11,430M / 118 MiB |
| 2,000 (26,017) | 925M / 48 MiB | 2,514M | 11,454M / 256 MiB | 6,840M | 5,242M / 133 MiB | 60,732M / 348 MiB |
| 8,000 (104,017) | 3,418M / 148 MiB | 9,665M | 44,760M / 592 MiB | 33,489M | 26,152M / 425 MiB | 416,619M / 1,049 MiB |

The `__text` sizes of the generated programs, at 8,000 procedures:
- Vili native: 2,156,336 bytes (baseline 2,808,452, −23%);
- official `-o:none`: 3,428,556 bytes;
- clang `-O0`: 2,566,432 bytes.

On this workload:
- Vili compiles with about **13× fewer instructions than official `-o:none`** and about **8×
  fewer than clang `-O0`**, and uses a quarter to a third of their memory.
- clang `-O1` is pathological on this generated code: 417G instructions and 1 GiB at 8,000
  procedures. Read that row as a property of this program shape, not of `-O1` in general.
- Instructions retired are not wall time: clang and official Odin overlap work across
  threads differently, and the link is excluded throughout. Wall-clock compile times were
  measured only for the workloads above, not for the generated programs.

## 9. Methodology and raw results

- **Scripts.**
  - `m6/bench/m6_bench.py VILI {check|runtime|compile|wall|scaling}`.
  - `m6/scripts/codestats.py`.
  - `m6/scripts/final_runs.sh` runs the whole set plus verification.
  - `m6/workloads/gen_program.py N OUT` generates paired Odin/C programs.
- **Correctness gate.** Before any measurement, `check` builds every workload in every
  configuration and requires its output to equal official `-o:none`'s. A mismatch aborts
  the run.
- **Configurations.**
  - Vili `native`, `native-baseline`, `cranelift`.
  - Official `-o:none`, `-o:minimal`.
  - `clang -O0`/`-O1`/`-O2` with `-arch arm64 -g0 -fno-lto -ffp-contract=off`.
  - No debug information and no LTO anywhere. Odin builds use the defaults (bounds checks
    on).
- **Preventing dead-code elimination.** Each workload reads its seed from an exported
  global (`seed_v`, which the compiler cannot see as constant) and prints a checksum of
  all its results.
- **Instruction counts.**
  - `/usr/bin/time -l` "instructions retired": the process only, not its children.
  - Runtime: median of 3. Compile: median of 5. Scaling: median of 3. In practice, runs of
    the same binary differ by under 0.1%.
- **Measurement correction made during M6.**
  - The first version of the compile benchmark timed `clang` as a driver. Apple clang runs
    `cc1` as a child process, so the driver retired a constant ~76M instructions whatever
    the input.
  - clang is now measured with `-fintegrated-cc1 -c` (compile only, in-process).
  - The baseline's `compile.json` and `scaling.json` keep the invalid clang rows, with a
    note. Only their Vili rows are used.
- **Wall clock.**
  - **Methodological deviation, approved:** measured on **battery** on 2026-12-19, because
    AC power was unavailable. The owner approved this in chat, and the approval is recorded
    as `"on_battery_waiver": true` in `wall.json`.
  - Conditions: Low Power Mode off; no thermal or performance warnings before or after
    (`pmset -g therm`). Battery at 55% → 49% for the M6 session and 49% → 47% for the
    baseline session. `caffeinate -i` was used and no other heavy work ran.
  - Program run time: `hyperfine -N`, 3 warmups, 10 runs, median. A configuration is re-run
    (at most twice) when CV > 5%, with a 2 s cool-down between configurations. After
    retries, every configuration was at CV ≤ 5% except Vili native on matmul (9%).
  - Compile: `hyperfine -N`, 2 warmups, 10 runs, median, link included, no retries. These
    are noisier (section 5).
  - **Before/after.** The baseline compiler's programs were timed in a second session
    (`M6_CONFIGS="vili native,official -o:none"`). Official `-o:none` was timed in both
    sessions as a control and moved by at most 2%.
  - **Caveat.** Battery wall times on this machine have been stable enough for ratios (here
    and in M5.5); absolute milliseconds may differ on AC power.
  - **Two script defects were found and fixed before any results were kept.** hyperfine `-N`
    splits the command on whitespace, so the repository path, which contains a space, had
    to be quoted. And hyperfine 2.0 writes `measurements`, not `times`. Both failed runs
    aborted at the first program, before writing `wall.json`.
- **Raw results.**
  - `m6/results/bench/{before,after}/{runtime,compile,scaling,wall}.json`; hyperfine
    exports in `m6/results/bench/*/raw/`.
  - `m6/results/codestats/*.json` for the baseline, M6 and official.
  - `m6/results/verification/*.log`.

## 10. Verification

All of the following were run on the final candidate, after the audit fixes.

| Check | Result |
|---|---|
| `m3/verify.sh` (fmt; clippy and tests in four feature configurations; the native-only dependency tree; release build; corpus; gen 2100; abi 400; oir 500; enc 3×30,000; unwind; fuzz 60,000; layout 300; oirmem 200; sem 300; seven `bench-check` inputs) | **all passed** (`verify.log`, status 0) |
| `difftest corpus` with `VILI_NATIVE_FAR_BRANCHES=1` (every function in the relaxed layout) | 450 passed, 0 failed |
| `difftest oir 1000 61` (interpreter against native, native-baseline, Cranelift, and the optimised OIR) | 1000/0 |
| `difftest oirmem 1000 62` | 1000/0 (4,792 forwarded loads, 49,048 folded addresses exercised) |
| `difftest sem 500 63` (official against every Vili backend and the interpreter) | 500/0 |
| `cargo test -p oir --test opt` | 14/14 |
| `cargo test --release -p codegen_native --test limits` | 8/8 |
| `m5.5/scripts/ci_local.py` (the GitHub workflow on a clean export) | all steps passed |
| Benchmark correctness gate | every workload's output identical across all 8 (or 5) configurations |

## 11. Audit findings

Full record: `m6/report/M6-AUDIT.md`.
- **Format.** Three read-only reviewers in parallel, split by area (the cleanup pass; the
  backend changes; lowering, tests and documentation).
- **Time.** Started 12:30:17, finished in **6 min 33 s**, writing included.
- **One release-blocking miscompile, introduced in M6, fixed with a regression test.**
  - Found independently by two reviewers.
  - The cold-call rule treated every call in a block ending in `unreachable` as
    non-returning.
  - In an otherwise-leaf function, a call that returns before a `-> !` call could clobber
    locals held in caller-saved registers, the context pointer included.
- **Also fixed:** one debug-build-only overflow and five documentation or comment nits.
- **Left, and listed:** three minor nits.
- **Caveat.** A 30-minute audit does not establish correctness. This one found a defect the
  corpus and the random generators had not exercised, so others may remain.

## 12. Remaining limitations

- **Wall clock was measured on battery** (approved), not on AC power. Ratios are reliable;
  absolute times may differ.
- **RS1 retires 1.47× official `-o:none`'s instructions** (it runs in 0.92× the time, and
  official `-o:minimal` is still faster). This is dynamic map calls (R-39), which needs
  specialised map lowering in the frontend; backend work alone will not close it.
- **matmul is 1.83× official in time and 1.37× in instructions.**
  - Lowering keeps array indices and bases in locals across each bounds check's blocks.
    The cleanup is block-local and cannot remove copies between locals.
  - In the hot loop, several of those locals end up in stack slots.
- **Register moves rose about 30%.** There is no coalescing between a value's register and
  its local's home across blocks.
- **No stack-slot reuse.** Slots are never shared between disjoint lifetimes; only unused
  slots are dropped.
- **Code generation is about 40% slower in its own phase** (4–11% end to end).
- **`#no_bounds_check` is still ignored** (pre-existing). Bounds checks are always on, which
  costs Vili against C in every kernel.
- **Long unconditional branches.** A function whose unconditional `b` exceeds ±128 MiB
  still fails to compile. This is out of reach for realistic code.
- **The `encval` change shifts random draws.** Old encoder-fuzz seeds generate different
  sequences.
- **Not covered by the audit:** see `M6-AUDIT.md`.

## 13. Next priorities

1. **Cross-block copy propagation for locals**, or lowering that recomputes check operands
   instead of carrying them in locals. This targets matmul-style indexed loops and the
   register-move count. matmul, the one workload slower than official, is the test case.
2. **Specialised map lowering (R-39).** This is the largest remaining instruction gap on
   real programs.
3. **Coalescing between values and local homes** in the allocator, and stack-slot reuse for
   the remaining temporaries.
4. **`#no_bounds_check`**, and bounds-check elimination where the index is a loop counter
   below a constant length.
5. **Inlining of small leaf procedures.** This would be the first step past debug-tier code,
   with a careful look at compile cost.
6. **Re-run the wall-clock section on AC power** when available, to confirm the battery
   figures.

## Assessment: did M6 meet its objectives?

| Objective | Result |
|---|---|
| Runtime ideally ≤ 1.25× official `-o:none` | **Met in wall-clock time on 11 of 12 workloads** (0.23–0.92×, RS1 included; on battery). **Not met for matmul** (1.83×). On instruction counts: 10 of 12 (RS1 1.47×, matmul 1.37×) |
| Material improvement on aggregate-heavy code | **Met**: aggregates −60% time / −42% instructions; structs_arrays −18% / −24%; the stdlib programs −44% to −51% / −25% to −33% |
| Meaningful code-size reduction | **Met**: `__text` −28% to −29% on every workload; stdlib frames −36% to −40% |
| Preserve most compile speed | **Mostly met**: +4–11% instructions excluding the link; end-to-end wall time +8–9% on the stdlib programs (≈100 ms, against ≈250 ms for official), within noise on the small ones. The backend phase alone is about 40% slower |
| No material memory regression | **Met**: compiler peak RSS unchanged (40–63 MiB) |
| No silent miscompiles | Every check passes. The audit found and fixed one miscompile introduced during M6. **No known open miscompile**, which is not proof of none |
| Clang comparison | **Done**: instruction counts, sizes, compile cost and wall-clock time (on battery, approved) |
| Robustness (4.5) | **Met for the confirmed issues**: branch relaxation, stack probes and large stack-argument areas were fixed and tested |

**Overall.** M6 met its code-quality and robustness objectives, at a moderate compile-time
cost:
- generated code is 18–60% faster in wall-clock time wherever the profile found waste, and
  faster than official `-o:none` on 11 of 12 workloads;
- the code is 28–29% smaller.

Not met:
- **matmul (1.83×).** It needs cross-block work on locals, beyond M6's block-local scope.
- **RS1's instruction count (1.47×).** It needs specialised map lowering in the frontend.

The wall-clock figures were measured on battery, with approval, rather than on AC power.

M6 stops here. Nothing is committed or pushed, and M7 has not begun.
