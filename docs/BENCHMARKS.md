# Benchmark methodology and current results

Vili's performance claims are limited to what has been measured, with the workload, the configuration and the raw data recorded alongside each number. This document describes the method and summarizes the current results. The milestone reports give the full tables.

## What is compared

- **The baseline:** the official Odin compiler `dev-2026-12` (commit `709b1cf`), the official macOS arm64 release binary, at `-o:none` (its unoptimized build) and `-o:minimal` (its default).
- **Vili:** the release configuration, native backend only. Cranelift appears only in separate backend-to-backend tables of the milestone reports.
- **Hardware:** one MacBook Air (M2, 8 GB, fanless), macOS 27.2.

**The two compilers do unequal work.** Vili implements a subset of Odin, checks library code only as far as a program reaches it, emits no debug information and does not optimize. The official compiler checks and generates code for everything it reaches, with debug-capable output. A faster Vili build of the same program therefore does **not** show that Vili is generally faster than the official compiler.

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

## M6 results

M6 compared Vili with official Odin, Cranelift and Apple Clang on paired C/Odin workloads,
the standard-library programs and generated programs (`m6/bench/m6_bench.py`). Wall-clock
times were measured on battery with the owner's approval (2026-12-19); ratios are reliable,
absolute times may differ on AC power.

| | Official `-o:none` | Official `-o:minimal` | Vili (M6) | Vili (v0.1.0-alpha.1) |
|---|---:|---:|---:|---:|
| Run time, RS1 / RS2 / RS3 | 50.7 / 84.2 / 86.2 ms | 35.0 / 55.0 / 53.2 ms | 46.5 / 49.4 / 44.6 ms | 86.2 / 88.3 / 90.5 ms |
| Whole build incl. link, RS1 / RS2 / RS3 | 256 / 250 / 246 ms | 233 / 224 / 225 ms | 106 / 97 / 100 ms | 97 / 90 / 91 ms |

- **Generated code, wall clock.** Relative to official `-o:none`: 0.23–0.92 on 11 of 12
  workloads, 1.83 on matmul. clang `-O1`/`-O2` are faster than Vili on 7 of the 9 paired
  kernels (up to 11×).
- **Generated code, instructions retired.** Relative to official `-o:none`:
  - 0.43–0.89 on 10 of 12 workloads;
  - 1.37 on matmul and 1.47 on RS1 (map-heavy).

  Against the v0.1.0-alpha.1 baseline:
  - 0–42% fewer instructions;
  - `__text` 28–29% smaller.

  clang `-O1` and `-O2` retire up to 20× fewer instructions than Vili.
- **Compiler.** 4–11% more instructions than v0.1.0-alpha.1 (excluding the link). Peak
  memory is unchanged. On a 104k-line generated program, Vili retires 3.4G instructions:
  - official `-o:none`: 44.8G;
  - clang `-O0`: 26.2G.

Details: [m6/report/M6-report.md](../m6/report/M6-report.md).

## M5.5 results (release candidate)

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
# Build a release candidate and use its installed binary (see docs/release/INSTALL.md).
python3 -I m5.5/bench/m55_bench.py official <installed vili> counts           # instruction counts and memory
python3 -I m5.5/bench/m55_bench.py official <installed vili> e2e runtime      # wall times, on AC power
python3 -I m5.5/bench/m55_bench.py backends target/release/vili counts e2e    # native vs Cranelift
```

The harness needs the official release binary in `third_party/odin-release/` (see [m0/README.md](../m0/README.md)) and `hyperfine`. `M55_BENCH_OUT` writes results to another directory, so recorded results are not replaced.

## Earlier measurements

Each milestone measured what was relevant at the time:
- **M0:** the official compiler alone.
- **M2:** the original backend against Cranelift.
- **M4 and M5:** the runtime and the standard library.

These reports are historical: their numbers describe the compiler at that milestone. Their locations are listed in [docs/README.md](README.md).
