#!/bin/bash
# M3B timed benchmarks on AC power, in one session:
#  1. the M2 suite (m2/bench/bench.py: backend, retry, e2e, runtime) and the M3A frontend
#     benchmark (m3/bench/frontend.py), first with the frozen M3A build (work/m3a-bin), then
#     with the M3B build (work/m3b-bin) - the M2 scalar workloads, so M3B's language work is
#     measured separately from M3A's architecture work;
#  2. the M3B aggregate-heavy suite (m3/bench/m3b_bench.py) with the M3B build (the M3A
#     build cannot compile those programs).
# Results: m3/results/m3b-timed/{m3a-build,m3b-build} (M2 suite), m3/results/frontend/
# {m3a-build-2,m3b-build} (frontend) and m3/results/m3b-bench/. m2/results is never written.
#   bash m3/bench/m3b_timed.sh            (from the project root, machine idle, on AC power)
set -eu
cd "$(dirname "$0")/../.."
ROOT=$(pwd)
if ! pmset -g batt | grep -q "AC Power"; then echo "not on AC power; aborting"; exit 1; fi
for d in work/m3a-bin work/m3b-bin; do [ -x $d/vili ] && [ -x $d/difftest ] || { echo "missing $d"; exit 1; }; done
run() {
  local label=$1 dir=$2 felabel=$3
  echo "#### $label ($dir) $(date '+%H:%M:%S')"
  pmset -g batt | head -1
  VILI_BIN=$dir/vili DIFFTEST_BIN=$dir/difftest BENCH_RESULTS=m3/results/m3b-timed/$label \
    caffeinate -dims python3 -I m2/bench/bench.py backend retry e2e runtime
  VILI_BIN=$dir/vili DIFFTEST_BIN=$dir/difftest caffeinate -dims python3 -I m3/bench/frontend.py "$felabel"
}
run m3a-build "$ROOT/work/m3a-bin" m3a-build-2
run m3b-build "$ROOT/work/m3b-bin" m3b-build
echo "#### m3b suite $(date '+%H:%M:%S')"; pmset -g batt | head -1
VILI_BIN=$ROOT/work/m3b-bin/vili DIFFTEST_BIN=$ROOT/work/m3b-bin/difftest caffeinate -dims python3 -I m3/bench/m3b_bench.py
echo "#### done $(date '+%H:%M:%S')"; pmset -g batt | head -1
