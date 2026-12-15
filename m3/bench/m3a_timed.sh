#!/bin/bash
# M3A timed benchmarks on AC power: the M2 benchmark suite (m2/bench/bench.py) and the M3A
# frontend benchmark (m3/bench/frontend.py), first with the frozen M2 build, then with the
# M3A build, in one session. Results go to m3/results/m2-reproduction/{m2-build,m3a-build}
# and m3/results/frontend/{m2-build,m3a-build}; m2/results is never written.
#   bash m3/bench/m3a_timed.sh            (from the project root, machine idle, on AC power)
set -eu
cd "$(dirname "$0")/../.."
ROOT=$(pwd)
if ! pmset -g batt | grep -q "AC Power"; then echo "not on AC power; aborting"; exit 1; fi
run() {
  local label=$1 dir=$2
  echo "#### $label ($dir) $(date '+%H:%M:%S')"
  pmset -g batt | head -1
  VILI_BIN=$dir/vili DIFFTEST_BIN=$dir/difftest BENCH_RESULTS=m3/results/m2-reproduction/$label \
    caffeinate -dims python3 -I m2/bench/bench.py backend retry e2e runtime
  VILI_BIN=$dir/vili DIFFTEST_BIN=$dir/difftest caffeinate -dims python3 -I m3/bench/frontend.py "$label"
}
run m2-build "$ROOT/work/baseline-bin"
run m3a-build "$ROOT/work/target-m3/release"
echo "#### done $(date '+%H:%M:%S')"; pmset -g batt | head -1
