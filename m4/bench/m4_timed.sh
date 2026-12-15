#!/bin/bash
# M4 timed benchmarks on AC power, in one session (machine idle):
#  1. the M2 suite (m2/bench/bench.py: backend, retry, e2e, runtime) and the M3A frontend
#     benchmark (m3/bench/frontend.py), with the M3 build (work/m3-commit-bin, built from
#     commit 29e5467) and then the M4 build (work/m4-bin): the M2 scalar workloads in subset
#     mode, so M4's changes are measured on unchanged inputs;
#  2. the M3B aggregate suite (m3/bench/m3b_bench.py) with both builds;
#  3. the M4 suite (m4/bench/m4_bench.py e2e runtime) with the M4 build: compilation and
#     generated code with the real base:runtime (the M3 build cannot compile the runtime).
# Results: m4/results/{m2-suite,frontend,m3b-suite}/{m3-build,m4-build} and
# m4/results/m4-bench/. Nothing under m2/results or m3/results is written.
#   bash m4/bench/m4_timed.sh            (from the project root, machine idle, on AC power)
set -eu
cd "$(dirname "$0")/../.."
ROOT=$(pwd)
if ! pmset -g batt | grep -q "AC Power"; then echo "not on AC power; aborting"; exit 1; fi
for d in work/m3-commit-bin work/m4-bin; do [ -x $d/vili ] && [ -x $d/difftest ] || { echo "missing $d"; exit 1; }; done
run() {
  local label=$1 dir=$2
  echo "#### $label ($dir) $(date '+%H:%M:%S')"
  pmset -g batt | head -1
  VILI_BIN=$dir/vili DIFFTEST_BIN=$dir/difftest BENCH_RESULTS=$ROOT/m4/results/m2-suite/$label \
    caffeinate -dims python3 -I m2/bench/bench.py backend retry e2e runtime
  RESULTS_ROOT=$ROOT/m4/results/frontend VILI_BIN=$dir/vili DIFFTEST_BIN=$dir/difftest \
    caffeinate -dims python3 -I m3/bench/frontend.py "$label"
  RESULTS_ROOT=$ROOT/m4/results/m3b-suite/$label VILI_BIN=$dir/vili DIFFTEST_BIN=$dir/difftest \
    caffeinate -dims python3 -I m3/bench/m3b_bench.py
}
run m3-build "$ROOT/work/m3-commit-bin"
run m4-build "$ROOT/work/m4-bin"
echo "#### m4 suite $(date '+%H:%M:%S')"; pmset -g batt | head -1
VILI_BIN=$ROOT/work/m4-bin/vili caffeinate -dims python3 -I m4/bench/m4_bench.py e2e runtime
echo "#### done $(date '+%H:%M:%S')"; pmset -g batt | head -1
