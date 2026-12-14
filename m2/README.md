# M2 — reproduction

All commands run from the project root on the M2 MacBook Air, on AC power, with the machine otherwise idle. No privileged operations are needed. Tools are the ones installed in M0: Homebrew `llvm@22` (only llvm-mc and llvm-objdump, test-only) and `hyperfine`.

| What | Command | Output |
|---|---|---|
| Build everything | `cargo build --release` | `target/release/{odinc,difftest}` |
| Build a native-only odinc (no Cranelift/LLVM in the dependency graph) | `cargo build --release -p odinc --no-default-features --features native --target-dir target/cfg-native` | `target/cfg-native/release/odinc` |
| Full verification (fmt, clippy and tests in three configurations, dependency graph, corpus, 2,100 generated programs, ABI matrix, random OIR, encoder vs llvm-mc and clang, unwind, fuzzing, benchmark workload checks) | `bash m2/verify.sh` | `m2/results/verification/*.log` |
| Benchmarks (backend-only on identical OIR, end to end, generated-code runtime) | `python3 -I m2/bench/bench.py` then `python3 -I m2/bench/bench.py retry` | `m2/results/summary.json`, `m2/results/raw/*.json`, `m2/results/bench.log` |
| Tables used in the report | `python3 -I m2/bench/tables.py > m2/results/tables.md` | `m2/results/tables.md` |
| Machine-code statistics (stack traffic, frame sizes) | `python3 -I m2/bench/codestats.py > m2/results/codestats.md` | `m2/results/codestats.md`, `m2/results/raw/codestats.json` |
| A single backend measurement | `./target/release/difftest bench KIND SIZE SEED BACKEND REPS [OBJ]` | one JSON line |
| Pick a backend in odinc | `odinc build FILE -o OUT --backend native\|native-baseline\|cranelift`; `odinc --backends` | |

**Fixed seeds:**
- `gen 2100 2026`
- `abi 400 77`
- `oir 500 99`
- `enc 30000` with seeds 1, 2 and 3
- `fuzz 60000 77`
- benchmark workloads: seed 1

**Reproducers** of any failure are written under `work/difftest/{gen,abi,oir,enc,fuzz}/`.

**Earlier data is never modified:** M0 data (`m0/`) and M1 data (`m1/`) are not modified by any M2 script. A `--quick` benchmark run writes only to `work/m2bench/quick/`.

Report: `m2/report/M2-GateB-report.md`.
