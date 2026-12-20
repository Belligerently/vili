# Benchmark methodology and current results

Vili's performance claims are limited to what has been measured, with the workload, the configuration and the raw data recorded alongside each number. This document describes the method and summarizes the current results (M7) and the older ones. The milestone reports give the full tables.

## What is compared

- **The baseline:** the official Odin compiler `dev-2026-12` (commit `709b1cf`), the official macOS arm64 release binary, at `-o:none` (its unoptimized build) and `-o:minimal` (its default).
- **Vili:** the release configuration, native backend only. Cranelift appears only in separate backend-to-backend tables of the milestone reports.
- **Hardware:** one MacBook Air (M2, 8 GB, fanless), macOS 27.2.

**The two compilers do unequal work.** Vili implements a subset of Odin, checks library code only as far as a program reaches it and emits no debug information. Its native backend has one code quality level: a block-local cleanup and register allocation, always on, but no inlining, no global optimization and no optimizing mode. The official compiler checks and generates code for everything it reaches, through LLVM, with debug-capable output. A faster Vili build of the same program therefore does **not** show that Vili is generally faster than the official compiler.

## Method

1. **Correctness first.** Every program is built by both compilers and its output compared before anything is measured. A program that does not match is not measured.
2. **Instructions retired and peak memory** are taken from `/usr/bin/time -l` over the whole build, compile and link. They are the median of 5 runs, and do not depend on clock speed or power source.
3. **Wall times** come from `hyperfine`: 3 warm-up runs and 10 measured runs, reporting the median. A batch whose coefficient of variation exceeds 5% is re-run at most twice; after that it is reported as measured, with its variation. The method requires AC power, Low Power Mode off, and the thermal state recorded before and after.
4. **Generated code** is measured by building each run-time program with both compilers and timing the executables the same way. The times include process start-up.
5. **Raw data is kept.** Raw data and summaries are committed under each milestone's `results/` directory, discarded and retried runs included. Recorded measurements are never edited; later runs are added alongside.

## Workloads

- **H1:** a `core:fmt` hello world.
- **p01–p12:** small practical programs (7–44 lines) in `m5/programs`, using `core:fmt`, `strings`, `strconv`, `os`, `mem` and other packages; the 10 that Vili compiles are measured.
- **RS1–RS3:** run-time programs in `m5/bench/runtime`: sorting with a map, a `fmt` string builder, and `strconv`.

Most of the compile time of these programs is spent on library code, not on the user's few lines.

## M7.5 results (v0.1.0-alpha.3, current)

Measured on 2026-12-20 on AC power, Low Power Mode off, with no thermal warning (`m7.5/bench/m75_bench.py`). Method, full tables and raw data: [m7.5/results/bench/README.md](../m7.5/results/bench/README.md).

The configurations:
- official `-o:none` and `-o:minimal`;
- Vili M7.5, M7 (commit `56e6739`) and alpha.2, all three built from source with the native backend;
- the same pinned `core:` for every compiler.

The workloads are the 9 M6 paired programs, RS1–RS3, ols and odin-http's `minimal` example. Every build of a workload printed the same output, and every final batch had a CV ≤ 5%.

**M7.5 against M7 and alpha.2.**

| Metric | M7.5 / M7 | M7.5 / alpha.2 |
|---|---|---|
| Compiler instructions, 12 workloads | 0.988–1.006× | 0.999–1.016× |
| Whole-build wall time, 12 workloads | 0.994–1.011× | 0.977–1.021× |
| Generated-code instructions | 0.988–1.001× | — |
| Generated-code wall time | 0.992–1.011× | 0.972–1.014× |
| `__text` size | 0.83–0.84× (9 workloads), 0.97× (RS1–RS3) | — |
| ols and odin-http: compiler instructions (5 builds each) | 1.011×, 1.007× | alpha.2 builds neither |

`__text` shrank because the runtime's `#simd` procedures (`memory_equal`, `memory_compare`, the ChaCha8 refill) now use vector instructions instead of lane loops.

**Against official Odin.**
- **Compiler instructions:** 0.11–0.12× of `-o:none`.
- **Whole-build wall time:** 0.38–0.48× of `-o:none`.
- **Compile-time peak RSS:** 40–63 MiB for Vili, against 152–308 MiB for official.
- **Generated-code run time:** 0.23–0.93× as long as `-o:none` code, and 0.55–1.17× as long as `-o:minimal` code. Vili is slower than `-o:minimal` only on RS1, the map-heavy program.
- **Generated-code instructions:** more than `-o:minimal` on RS1 (1.82×), aggregates (1.42×), matmul (1.09×) and calls (1.08×).
- **ols:** 357 ms and 135 MiB, against 1043 ms and 666 MiB at `-o:none`.
- **odin-http:** 148 ms and 55 MiB, against 339 ms and 365 MiB.

**SIMD.** On five 16-byte vector kernels, Vili's code takes 0.28–1.48× as long as official `-o:none` code (0.83× over all five). Official `-o:speed` and Apple Clang `-O2` are 5–6× faster than Vili over all five. Vili does not optimize vector code: [docs/SIMD.md](SIMD.md#performance).

**Across sessions.** Wall times from different sessions are not comparable: the official compiler built ols in 1645 ms in the M7 session and in 1043 ms in this one. Instruction counts are comparable.

## M7 results (2026-12-19, superseded by M7.5)

Measured on 2026-12-19 on AC power, Low Power Mode off (`m7/bench/m7_bench.py`; method,
tables and raw data in [m7/results/bench/README.md](../m7/results/bench/README.md)). Vili is
the M7 working tree; alpha.2 is the `v0.1.0-alpha.2` tag built the same way; official is
`dev-2026-12`. All compilers read the same pinned `core:`. **M7 did not repeat the
wall-clock runs of generated code**; the generated-code figures below are instruction
counts, which are not wall time.

**M7 against alpha.2** (the 9 M6 paired workloads and RS1–RS3; median of 3 runs; each
workload printed identical output in every configuration):

| Metric (M7 / alpha.2) | Range over the 12 workloads |
|---|---|
| Compiler instructions | 1.006–1.012× |
| Generated-code instructions | 0.999–1.001× |
| `__text` size | 0.998–0.999× |

In these measurements M7 kept alpha.2's compile and generated-code performance within about
1%; the extra compiler work comes from the added language support.

**Against official Odin, instructions retired** (same runs):
- compile: 0.11–0.12× of official `-o:none`;
- generated code against `-o:none`: 0.41–1.00× on 11 workloads, and **1.32×** on RS1
  (as in alpha.2);
- generated code against `-o:minimal`: 0.54–0.97× on 8 workloads; Vili executes more
  instructions on **RS1 (1.82×), aggregates (1.42×), matmul (1.09×) and calls (1.08×)**.
  RS1 is dominated by map operations in `base:runtime`; Vili has no inlining, no global
  optimizer and no specialised map lowering.
- compile-time peak RSS: 40–63 MiB for Vili, 152–309 MiB for official.

The statement that alpha.2's generated code outperforms `-o:none` on all 12 workloads rests
on M6.5's wall-clock measurements (RS1 at 0.83× of `-o:none` in wall time, while executing
1.32× its instructions). M7's instruction counts match alpha.2's, but that does not prove
that its wall times are the same.

**Real projects** (unmodified, no debug information; hyperfine, 1 warm-up and 5 runs,
batches above 5% CV re-run at most twice and all kept; instructions and peak RSS from one
`/usr/bin/time -l` run):

| Project | Compiler | Build wall time (median) | Instructions | Peak RSS | Executable |
|---|---|---:|---:|---:|---:|
| ols | Vili | 445 ms | 3.21 G | 134 MiB | 3.64 MB |
| ols | official `-o:none` | 1645 ms | 38.0 G | 664 MiB | 4.39 MB |
| ols | official `-o:minimal` | 1632 ms | 34.5 G | 686 MiB | 3.88 MB |
| odin-http (`examples/minimal`) | Vili | 184 ms | 1.09 G | 56 MiB | 0.96 MB |
| odin-http | official `-o:none` | 495 ms | 7.82 G | 364 MiB | 0.80 MB |
| odin-http | official `-o:minimal` | 435 ms | 6.82 G | 365 MiB | 0.68 MB |

alpha.2 builds neither project. Vili's odin-http executable is 20% larger than official's
`-o:none` build. Correctness of these builds was checked separately (`scripts/project-check.sh`).

Limitations of these measurements:
- no run-time benchmark for the real projects: their generated code was checked for
  correctness, not timed;
- instruction counts ignore memory stalls and instruction-level parallelism;
- one machine, warm caches, official's default thread count;
- official builds with `-debug` were not measured;
- only two projects: markdown-preview's app and karl2d cannot be built by Vili.

## M6.5 results (v0.1.0-alpha.2; older)

These were the current results before M7. The generated-code wall times here are still the latest wall-clock measurements of generated code.


Measured on 2026-12-19 **on AC power** (`m6.5/bench/m65_bench.py`, results in
`m6.5/results/bench/`, tables in `m6.5/results/bench/tables.md`). Vili's three versions are
compared with each other, with official Odin, and (on paired C programs) with Apple Clang
21 at `-O0`, `-O1` and `-O2`. Instruction counts of the compiler are of the compiler
process alone (`/usr/bin/time -l` does not count the `clang`/`ld` child that links), so
they exclude the link; wall times of whole builds include it.

| | Official `-o:none` | Official `-o:minimal` | Vili alpha.2 (M6.5) | Vili M6 | Vili alpha.1 |
|---|---:|---:|---:|---:|---:|
| Run time, RS1 / RS2 / RS3 (ms) | 51.2 / 84.4 / 86.0 | 35.5 / 55.5 / 53.7 | 42.4 / 38.4 / 29.3 | 47.0 / 49.6 / 45.1 | 84.0 / 88.6 / 90.7 |
| Whole build incl. link, RS1 / RS2 / RS3 (ms) | 245 / 243 / 234 | 220 / 208 / 208 | 98 / 91 / 92 | 106 / 96 / 97 | 98 / 90 / 91 |
| Compiler instructions excl. link, RS1 (millions) | 5,835 | 4,990 | 704 | 833 | 754 |
| Compiler peak memory, RS1 (MiB) | 309 | 307 | 42 | 43 | 42 |

- **Generated code, wall clock.** Relative to official `-o:none`, 0.23–0.93 on all 12
  workloads (matmul 0.93; it was 1.96 at M6). Official `-o:minimal` is faster than Vili on
  RS1 (35.5 against 42.4 ms). clang `-O1`/`-O2` are faster than Vili on 7 of the 9 paired
  kernels, by up to 5.5× (matmul).
- **Generated code, instructions retired.** Relative to official `-o:none`, 0.41–1.00 on
  11 of 12 workloads, and 1.32 on RS1 (map-heavy: Vili calls the runtime's generic map
  procedures where official specialises them). clang `-O1`/`-O2` retire up to 15× fewer.
- **Part of the standard-library gain is not code generation.** The `base` and `core`
  libraries use `#no_bounds_check` in 167 files; alpha.1 and M6 ignored it, alpha.2 honours
  it, as official Odin always has. Measured separately
  (`m6.5/results/attribution/attribution.txt`), it accounts for about half of the M6 → M6.5
  instruction reduction on RS1 and RS2 and a third on RS3, and for most of RS1's smaller
  `__text`. The paired C/Odin kernels do not use the directive; their gains are code
  generation only.
- **Compiler.** 3.7–6.6% fewer instructions than alpha.1 and 7–16% fewer than M6 (link
  excluded); whole-build wall time back to alpha.1's (within 1.4%); peak memory unchanged.
  The code-generation phase on its own still costs more than at alpha.1 (on a 104k-line
  program 853M against 589M instructions); the frontend became cheaper by more than that.
- **Large generated programs** (`m6/workloads/gen_program.py`: N small procedures with
  arithmetic, a loop, a branch, a struct and calls, in Odin and equivalent C):

  | Lines (procedures) | Vili alpha.2 | Official `-o:none` | Official `-o:minimal` | clang `-O0` | clang `-O1` |
  |---|---:|---:|---:|---:|---:|
  | 26k (2,000): whole build, ms | 88 | 1,074 | 665 | 579 | 6,374 |
  | 104k (8,000): whole build, ms | 254 | 4,105 | 3,074 | 3,006 | 113,126 |
  | 104k: peak memory, MiB | 145 | 593 | 582 | 426 | 1,240 |
  | 208k (16,000): whole build, ms | 508 | 8,422 | 9,055 | 10,360 | — |
  | 208k: peak memory, MiB | 273 | 1,039 | 1,011 | 820 | — |

  Clang compiles each program as one translation unit, on which its `-O1` (and, to a
  lesser degree, `-O0`) scale worse than linearly; that does not describe clang on normal
  multi-file C programs. Official Odin generates code for all of `base:runtime` and with
  debug-capable LLVM; Vili does less work. These programs run for 2–3 ms, mostly process
  start-up, so their run times say little about code quality.

Details: [m6.5/report/M6.5-report.md](../m6.5/report/M6.5-report.md).

## M6 results (historical)

M6 measured the same workloads (`m6/bench/m6_bench.py`), with wall-clock times on battery
(approved). Generated code ran 0.23–0.92× as long as official `-o:none` on 11 of 12
workloads and 1.83× on matmul; the compiler retired 4–11% more instructions than alpha.1,
and its code-generation phase took 53–78% more instructions (see the correction at the top
of [m6/report/M6-report.md](../m6/report/M6-report.md)).

## M5.5 results (historical, alpha.1 release candidate)

Measured in M5.5 on the release candidate. The instruction counts are from the final, hardened release candidate.

| | Official `-o:none` | Official `-o:minimal` | Vili |
|---|---:|---:|---:|
| Whole build, instructions retired (H1, p01–p12) | 5,179–6,752 M | 4,379–5,781 M | 676–871 M |
| Peak memory | 293–322 MiB | 292–322 MiB | 41–46 MiB |
| Whole build, wall time | 214–241 ms | 190–215 ms | 85–102 ms |
| Run time of generated code, RS1 / RS2 / RS3 | 50 / 83 / 84 ms | 35 / 54 / 53 ms | 82 / 87 / 89 ms |
| `__text` size of the executables | 1× | smaller | 1.25–1.71× |

Notes:
- **Power source.** The wall times were measured on battery power with Low Power Mode off, a deviation from the method that the project owner waived. The waiver is recorded in each `summary.json`.
- **Hardening.** The final hardening pass added about 2.9% to Vili's instruction counts (about 1–2 ms per build). The wall times were not re-measured after it.
- **Linking.** About 32 ms of each Vili build is the `clang`/`ld` link, which both compilers use.
- **Generated code is slower.** Code generated by Vili runs 1.05–1.63× as long as official `-o:none` code. The known causes are:
  - no copy elision for aggregates;
  - no stack-slot reuse;
  - large frames.

Full tables: [m5.5/report/M5.5-COMPLETE-REPORT.md](../m5.5/report/M5.5-COMPLETE-REPORT.md), section 9. Raw data:
- `m5.5/results/bench/`;
- `m5.5/results/bench-hardening/`.

## Reproducing

```sh
# M7 comparison (M7 against alpha.2 on the M6.5 workloads; real projects). See
# m7/results/bench/README.md for the alpha.2 build and the projects' setup.
python3 -I m7/bench/m7_bench.py target/release/vili regress
python3 -I m7/bench/m7_bench.py target/release/vili projects

# M6.5 comparison (alpha.2, M6 and alpha.1 compilers; official Odin; Apple Clang). The M6 and
# alpha.1 compilers are release builds of commits 2d66810 and v0.1.0-alpha.1, passed with
# M65_VILI_M6 and M65_VILI_ALPHA1. Wall-clock sections refuse to run on battery.
python3 -I m6.5/bench/m65_bench.py target/release/vili runtime    # instructions, sizes
python3 -I m6.5/bench/m65_bench.py target/release/vili compile    # compiler instructions, memory
python3 -I m6.5/bench/m65_bench.py target/release/vili wall       # wall times (hyperfine)
python3 -I m6.5/bench/m65_bench.py target/release/vili large      # generated programs, $M65_SIZES
python3 -I m6.5/scripts/tables.py > tables.md                      # the report's tables
```

The harness needs the official release binary in `third_party/odin-release/` (see [m0/README.md](../m0/README.md)) and `hyperfine`. `M65_BENCH_OUT` writes results to another directory, so recorded results are not replaced. The M5.5 harness (`m5.5/bench/m55_bench.py`) still runs the M5.5 measurements.

## Earlier measurements

Each milestone measured what was relevant at the time:
- **M0:** the official compiler alone.
- **M2:** the original backend against Cranelift.
- **M4 and M5:** the runtime and the standard library.

These reports are historical: their numbers describe the compiler at that milestone. Their locations are listed in [docs/README.md](README.md).
