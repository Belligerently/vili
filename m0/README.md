# M0: benchmarking the official Odin compiler

M0 measures how fast the official Odin compiler (`dev-2026-12`, commit
`709b1cf510c95f4890976aae2f57e06e2efde230`) builds code on Apple Silicon macOS,
where the time goes, and how much memory it uses. It contains no code from our
own compiler.

## Reproduce

Prerequisites:
- macOS on Apple Silicon, connected to AC power
- Homebrew `llvm@22` 22.1.8 (used only for the optional source-build cross-check) and `hyperfine` 2.0.0
- system `python3` (standard library only)

```sh
# 1. Pinned sources (third_party/ is git-ignored)
git clone --depth 1 --branch dev-2026-12 https://github.com/odin-lang/Odin.git third_party/odin
git -C third_party/odin rev-parse HEAD   # must print 709b1cf510c95f4890976aae2f57e06e2efde230

# 2. Reference compiler: the official release binary
mkdir -p third_party/odin-release && cd third_party/odin-release
gh release download dev-2026-12 --repo odin-lang/Odin --pattern 'odin-macos-arm64-dev-2026-12.tar.gz'
shasum -a 256 odin-macos-arm64-dev-2026-12.tar.gz   # bb143e9cfcab34212fe431d40d8b728d75e6d1fd6491d7c0fa91cf97e07ec1fe
tar -xzf odin-macos-arm64-dev-2026-12.tar.gz && cd ../..

# 3. Real-world corpus, pinned to the last commit before 2026-12-02
#    (see m0/env/env.json for the SHAs): ols, karl2d, odin-http

# 4. Synthetic workloads (deterministic, seed 20261213)
python3 -I m0/scripts/gen_synthetic.py m0/workloads/synthetic/10k  --packages 20  --procs 30
python3 -I m0/scripts/gen_synthetic.py m0/workloads/synthetic/100k --packages 100 --procs 64
python3 -I m0/scripts/gen_synthetic.py m0/workloads/synthetic/1m   --packages 500 --procs 128

# 5. Run every batch (about 1.5–3 h; resumable), then aggregate
sh m0/scripts/run_all.sh
python3 -I m0/scripts/aggregate.py
```

The 1M-line synthetic project (W7c) is left out by default. M0 ran only its check, as a separate command:

```bash
python3 -I m0/scripts/bench.py matrix --workloads W7c_syn1m --configs C5_check
```

## Layout

| Path | Contents |
|---|---|
| `m0/scripts/bench.py` | Benchmark driver. Batches: `env`, `matrix`, `link`, `edits`, `threads`, `runtime` |
| `m0/scripts/gen_synthetic.py` | Synthetic project generator |
| `m0/scripts/toggle.py`, `bump.py` | Source-edit helpers used by hyperfine `--prepare` |
| `m0/scripts/aggregate.py` | Builds the CSV files and `m0/report/tables.md` |
| `m0/workloads/` | W1/W2 programs and the synthetic projects |
| `m0/env/env.json` | Versions, hardware, SHAs |
| `m0/results/raw/` | Every raw measurement, including retries. `_smoke_battery_not_reported/` holds development smoke tests and is never reported |
| `m0/results/summary.csv` | One row per measured cell |
| `m0/report/M0-report.md` | Report and Gate A assessment |
| `m0/report/DEVIATIONS.md` | Deviations from the approved methodology |

## Methodology summary

- **Warm file cache only.** No privileged operations and no system-setting changes.
- **Power check.** Each batch refuses to run on battery and records thermal state.
- **Wall time.** hyperfine with 3 warmup and 10 measured runs (1 and 5 when a build takes over 30 s). A cell whose coefficient of variation exceeds 5 % is re-run at most twice; after that the variance is reported as-is.
- **Phase timings.** Taken from Odin's `-export-timings:json`, with 5 instrumented samples for important cells and 3 otherwise. These are elapsed stage times on the main thread, not summed CPU time. CPU time (user+sys) and peak RSS come from hyperfine and `/usr/bin/time -l`.
- **Throttling indicators.** The M0 machine is a fanless MacBook Air, which throttles under sustained load without any `pmset` warning. The tables therefore also report:
  - *Drift %*: the median of the last 3 hyperfine runs against the first 3;
  - *First-runs wall*: the cool instrumented runs;
  - *Instructions retired*, which does not depend on clock speed.
- **Link and debug info.** Measured on their own by replaying the exact `clang` and `dsymutil` commands captured with `-show-system-calls -keep-temp-files`.
- **Synthetic workloads.** Generated code is reachable from `main` and takes runtime input (argument count and bytes). It folds into a printed checksum. Validity checks:
  - checksums are identical across all `-o` levels;
  - checksums change when the input changes;
  - every generated procedure exists as a symbol at `-o:none`.
