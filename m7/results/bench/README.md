# M7 benchmarks

This page gives everything needed to trace and reproduce the M7 measurements: revisions, workloads, commands, flags, hardware, raw data, correctness checks and limitations. Results that are unfavourable to Vili are included.

## What was measured

| | |
|---|---|
| Vili (M7) | the M7 working tree: commit `71ffafd` plus the uncommitted M7 changes, built `cargo build --release --locked` |
| Vili alpha.2 | tag `v0.1.0-alpha.2` (commit `961dd3e`), exported with `git archive` into `work/m7/alpha2` and built the same way. Its `--version` says "unknown revision" because the archive has no `.git`. |
| Official Odin | release `dev-2026-12` (`709b1cf`), the binary from `scripts/fetch-official.sh`. `ODIN_ROOT` is set to the pinned upstream source for every compiler, so all of them read the same `core:`. |
| Machine | Apple M2 (8 cores), 8 GB, macOS 27.2.1, AC power, Low Power Mode off. Measured on 2026-12-19. |
| Harness | [`m7/bench/m7_bench.py`](../../bench/m7_bench.py); hyperfine 2.0.0; `/usr/bin/time -l` |
| Raw data | `regress.json`, `projects.json` and `raw/` (every hyperfine batch, including re-run batches) |

Commands:

```bash
python3 -I m7/bench/m7_bench.py target/release/vili regress
python3 -I m7/bench/m7_bench.py target/release/vili projects
```

## 1. M7 against alpha.2 (`regress.json`)

This section checks whether M7 kept alpha.2's performance.

- **Workloads:** the M6 paired workloads (`m6/workloads/pairs`, 9 programs) and the M5 standard-library workloads RS1–RS3.
- **Metrics:** instructions retired, as the CPU counts them, and peak RSS. Each figure is the median of 3 runs.
- **Builds:** Vili with `--backend native` and no debug information; official with `-o:none` and `-o:minimal`.
- **Correctness check:** each workload must print identical output in every configuration, or it is not measured. All 12 passed.

| Metric (M7 / alpha.2) | Range over the 12 workloads |
|---|---|
| compiler instructions | 1.006–1.012× (M7 compiles slightly more work: the added language support) |
| generated-code instructions | 0.999–1.001× (unchanged) |
| `__text` size | 0.998–0.999× |

**Conclusion:** M7 preserved alpha.2's compile and generated-code performance, within about 1% on these workloads.

### Against official Odin

These are the same runs, compared with official Odin.

| Workload | Compile instructions vs `-o:none` | Run instructions vs `-o:none` | Run instructions vs `-o:minimal` |
|---|---|---|---|
| aggregates | 0.11× | 0.47× | **1.42×** |
| calls | 0.11× | 0.67× | **1.08×** |
| float_arith | 0.11× | 0.64× | 0.85× |
| int_arith | 0.11× | 0.41× | 0.69× |
| loops | 0.11× | 0.49× | 0.59× |
| matmul | 0.11× | 1.00× | **1.09×** |
| pointers | 0.11× | 0.48× | 0.54× |
| sort | 0.11× | 0.47× | 0.66× |
| structs_arrays | 0.11× | 0.66× | 0.87× |
| RS1 (sort, map) | 0.12× | **1.32×** | **1.82×** |
| RS2 (fmt builder) | 0.12× | 0.77× | 0.97× |
| RS3 (strconv) | 0.12× | 0.68× | 0.93× |

Bold marks results where Vili's generated code executes more instructions.

**Instructions are not wall time.** RS1 executed 1.32× the instructions of `-o:none` in alpha.2 too: M6.5 measured 717 M against 543 M. In wall time, though, M6.5 measured RS1 at 0.83× of `-o:none`, and that wall-time result is the basis of the M7 brief's statement that alpha.2 outperforms `-o:none` on all 12 workloads (`m6.5/results/bench/tables.md`). M7 did not repeat the wall-time runs of generated code. M7's generated code executes the same instruction counts as alpha.2 (0.999–1.001×) and its `__text` is 0.998–0.999× alpha.2's, but these counts do not prove that the wall times are the same. RS1, which is dominated by map operations in `base:runtime`, runs 1.82× the instructions of official `-o:minimal`. Vili has no inlining and no global optimizer (see the M6 and M6.5 reports). Compile-time peak RSS was 40–63 MiB for Vili, against 152–309 MiB for official.

## 2. Real projects (`projects.json`)

- **Builds:** unmodified, no debug information.
  - ols: `src` with `-collection:src=…`.
  - odin-http: `examples/minimal`.
- **Wall clock:** hyperfine, 1 warm-up and 5 runs. A batch with a coefficient of variation above 5% is re-run at most twice, and every batch is kept. odin-http's Vili and official `-o:none` batches each needed one re-run.
- **Other metrics:** instructions and peak RSS come from one `/usr/bin/time -l` run.
- **Correctness:** checked separately by `scripts/project-check.sh`. Vili's ols passes 1081/1081 tests and gives identical LSP responses in 3/3 runs; odin-http passes its HTTP probe.

| Project | Compiler | Build wall time (median) | CV | Instructions | Peak RSS | Executable |
|---|---|---|---|---|---|---|
| ols | Vili native | **445 ms** | 0.2% | 3.21 G | 134 MiB | 3.64 MB |
| ols | official `-o:none` | 1645 ms | 1.0% | 38.0 G | 664 MiB | 4.39 MB |
| ols | official `-o:minimal` | 1632 ms | 3.4% | 34.5 G | 686 MiB | 3.88 MB |
| ols | Vili alpha.2 | does not build (dynamic-array literals were unsupported) | | | | |
| odin-http | Vili native | **184 ms** | 2.1% | 1.09 G | 56 MiB | 0.96 MB |
| odin-http | official `-o:none` | 495 ms | 0.9% | 7.82 G | 364 MiB | 0.80 MB |
| odin-http | official `-o:minimal` | 435 ms | 1.2% | 6.82 G | 365 MiB | 0.68 MB |
| odin-http | Vili alpha.2 | does not build (`[dynamic; N]T` was unsupported) | | | | |

Vili built ols 3.7× faster than official `-o:none`, with about a fifth of the peak memory. Vili's odin-http executable is 20% larger than official's `-o:none` build (0.96 MB against 0.80 MB).

## Limitations

- **No runtime benchmark for the real projects.** The generated code of ols and odin-http was checked for correctness but not timed: the projects have no repeatable performance workload. Generated-code speed is measured only on the small workloads above.
- **Instructions are not time.** Instruction counts are stable between runs, but they are not wall-clock time: they ignore memory stalls and instruction-level parallelism.
- **One machine, warm caches.** Everything was measured on one machine, warm caches only, with the official compiler's default thread count.
- **Debug information.** Official builds with `-debug` were not measured here; see M0 and M6.5 for those.
- **Two projects.** markdown-preview's app and karl2d cannot be built by Vili (Objective-C, `matrix`), so only two projects have build numbers.
