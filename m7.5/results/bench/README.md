# M7.5 benchmark results

Measured on 2026-12-20:
- one MacBook Air (Apple M2, 8 GB, fanless), macOS 27.2.1;
- AC power, Low Power Mode off, no thermal or performance warning recorded (`pmset -g therm`, saved in each file's `env`).

The harness is [`m7.5/bench/m75_bench.py`](../../bench/m75_bench.py); its docstring gives the commands. The SIMD kernels are measured by `m7.5/bench/simd/run.sh`.

## What was measured

| Configuration | What it is |
|---|---|
| `official -o:none`, `official -o:minimal` | the official `dev-2026-12` release binary (`709b1cf`) |
| `vili-m7.5 native` | the M7.5 release candidate "rc2" (see below) |
| `vili-m7 native` | Vili built from commit `56e6739` (M7) with `cargo build --release --locked`, from a `git archive` export |
| `vili-alpha2 native` | Vili built from tag `v0.1.0-alpha.2`, the same way |

`ODIN_ROOT` is the pinned upstream source for every compiler, so all of them read the same `core:`. The official compiler honours `ODIN_ROOT`, and its release directory's `base/` and `core/` are identical to that tree.

**The candidate.** "rc2" was built from the final M7.5 sources before the final audit. Its version string still reads `0.1.0-alpha.2`, because the version was bumped later, and it says "unknown revision" because the tree was not committed. So do M7's and alpha.2's: they were built from exports, which have no git metadata.

The audit fixes after rc2 touch:
- float `simd_reduce_min`/`max`;
- `fused_mul_add` on endian-specific floats;
- bit_set `in`;
- union constants;
- `@(private)` in `#+private file` files.

A spot check of the final candidate against rc2 on RS1–RS3 (median of 3 builds) gave:
- identical `__text`;
- compiler instructions within 0.6%;
- generated-code instructions within 0.5%.

## Files

| File | Contents |
|---|---|
| `regress.json` | The 12 workloads. Median of 3: compiler instructions retired and peak RSS (`/usr/bin/time -l`, whole build including the link) and instructions retired by the generated program. Also `__text` bytes, and per-phase compiler instructions from one Vili build with `--timings`. |
| `wall.json` | The 12 workloads with `hyperfine -N`: 3 warm-ups and 10 runs for each build and each generated program, reporting the median. A batch whose coefficient of variation is above 5% is re-run at most twice, and every batch is kept. All final batches had CV ≤ 5%. |
| `projects.json` | ols and odin-http's `examples/minimal`, built as directories. Wall clock as in `wall.json`, plus one `/usr/bin/time -l` run (instructions, peak RSS) and the executable's size. |
| `project-instruction-repeats.txt` | Five builds of each project by M7 and rc2. The single run in `projects.json` showed M7.5 5.2% above M7 on odin-http, and these repeats show that was an outlier. |
| `simd/` | The SIMD kernels: Vili, official `-o:none` and `-o:speed`, Apple Clang `-O0` and `-O2`. Each build of a kernel prints the same checksum. |
| `raw/` | hyperfine's JSON for every batch. |

Paths are written as `<repo>` (the repository), `<vili>`, `<vili-m7>` and `<vili-alpha2>` (the compiler binaries), and `~` (the home directory).

## Results

**The 12 workloads.** Compiler and generated-code instructions retired:

| Workload | Compiler instructions (M) | vs M7 | vs alpha.2 | vs official `-o:none` | Program instructions vs M7 | vs `-o:minimal` | `__text` vs M7 | Compiler peak RSS, Vili / official (MiB) |
|---|--:|--:|--:|--:|--:|--:|--:|--:|
| aggregates | 100 | 0.993 | 1.004 | 0.108 | 1.000 | 1.42 | 0.84 | 40 / 152 |
| calls | 99 | 0.998 | 1.004 | 0.110 | 1.000 | 1.08 | 0.83 | 40 / 152 |
| float_arith | 99 | 0.989 | 0.999 | 0.109 | 1.000 | 0.85 | 0.83 | 40 / 152 |
| int_arith | 99 | 0.998 | 1.005 | 0.110 | 1.000 | 0.69 | 0.83 | 40 / 152 |
| loops | 98 | 0.988 | 0.999 | 0.109 | 1.000 | 0.59 | 0.83 | 40 / 152 |
| matmul | 101 | 0.990 | 1.004 | 0.109 | 1.000 | 1.09 | 0.84 | 42 / 152 |
| pointers | 111 | 0.993 | 1.005 | 0.112 | 1.000 | 0.54 | 0.84 | 53 / 152 |
| sort | 119 | 0.996 | 1.004 | 0.112 | 0.988 | 0.65 | 0.84 | 62 / 152 |
| structs_arrays | 99 | 0.993 | 1.002 | 0.110 | 1.000 | 0.87 | 0.83 | 40 / 152 |
| RS1 | 722 | 1.005 | 1.016 | 0.123 | 0.999 | 1.82 | 0.97 | 42 / 308 |
| RS2 | 653 | 1.004 | 1.013 | 0.124 | 1.000 | 0.98 | 0.97 | 41 / 294 |
| RS3 | 664 | 1.006 | 1.015 | 0.123 | 1.001 | 0.93 | 0.97 | 42 / 298 |

Why `__text` shrank: the runtime's `#simd` procedures now compile to vector instructions instead of lane loops. For example, `chacha8rand_refill_simd128` went from 7168 to 4152 bytes, and `memory_equal` from 1680 to 696. See `m7.5/report/WORKLOG.md`, "Benchmarks: why `__text` shrank".

**Wall clock, medians in ms.** The build columns are whole builds, compile and link:

| Workload | Build: `-o:none` | `-o:minimal` | Vili M7.5 | Vili M7 | Run: `-o:none` | `-o:minimal` | Vili M7.5 | Vili M7 | Vili alpha.2 |
|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|
| aggregates | 94 | 92 | 43 | 42 | 167.6 | 46.3 | 38.9 | 39.1 | 39.2 |
| calls | 93 | 93 | 43 | 43 | 49.9 | 36.1 | 22.5 | 22.5 | 23.1 |
| float_arith | 93 | 92 | 42 | 42 | 70.5 | 46.4 | 26.2 | 26.2 | 26.2 |
| int_arith | 93 | 93 | 43 | 43 | 280.0 | 141.1 | 82.8 | 83.2 | 82.8 |
| loops | 94 | 92 | 42 | 42 | 453.4 | 669.0 | 375.6 | 374.9 | 375.3 |
| matmul | 93 | 93 | 43 | 43 | 61.1 | 97.0 | 56.7 | 56.8 | 56.8 |
| pointers | 97 | 98 | 46 | 46 | 55.9 | 65.2 | 50.9 | 51.3 | 51.0 |
| sort | 102 | 103 | 49 | 49 | 194.2 | 168.9 | 100.7 | 101.1 | 101.0 |
| structs_arrays | 92 | 92 | 42 | 42 | 16.5 | 11.2 | 7.0 | 7.0 | 7.1 |
| RS1 | 241 | 219 | 99 | 98 | 51.3 | 35.5 | 41.7 | 41.7 | 42.6 |
| RS2 | 238 | 218 | 92 | 92 | 86.0 | 55.7 | 38.6 | 38.2 | 38.1 |
| RS3 | 254 | 226 | 96 | 96 | 89.7 | 55.7 | 30.9 | 30.6 | 30.5 |

Run times include process start-up.

**Real projects.** Whole builds, unmodified sources, median of 10:

| | Official `-o:none` | Official `-o:minimal` | Vili M7.5 | Vili M7 |
|---|--:|--:|--:|--:|
| ols: build (ms) | 1043 | 1038 | 357 | 353 |
| ols: compiler peak RSS (MiB) | 666 | 695 | 135 | 134 |
| ols: instructions retired (G) | 38.1 | 34.5 | 3.28 | 3.18 |
| odin-http `minimal`: build (ms) | 339 | 317 | 148 | 145 |
| odin-http: compiler peak RSS (MiB) | 365 | 363 | 55 | 55 |
| odin-http: instructions retired (G) | 7.84 | 6.83 | 1.10 | 1.04 |

alpha.2 builds neither project. It stops at a dynamic-array literal in ols and at `[dynamic; N]` in `core:nbio`.

Five repeated builds of each (`project-instruction-repeats.txt`) put M7.5 at:
- +1.1% instructions over M7 on ols (3.208 G against 3.172 G);
- +0.7% on odin-http (1.047 G against 1.040 G).

The phases that grew are checking and lowering, about +2% each, from the added language support.

**Across sessions.** M7's report gave 445 ms (ols) and 184 ms (odin-http) for M7. Today, M7 takes 353 and 145 ms on the same machine. The official compiler was about 1.5× slower in the M7 session too (1645 against 1043 ms for ols at `-o:none`). So compare wall times within one session; instruction counts can be compared across sessions.
