#!/bin/bash
# M6 final runs on the frozen candidate: benchmarks (instruction counts, sizes, RSS; no
# wall-clock), then the full verification suite. Logs to m6/results/.
set -u
cd "$(dirname "$0")/../.."
V=target/release/vili
B=work/m6-base-bin/vili
L=m6/results/verification
for sec in runtime compile scaling; do
  M6_BENCH_OUT=m6/results/bench/after python3 -I m6/bench/m6_bench.py $V $sec > work/m6/after-$sec.log 2>&1 || echo "after $sec FAILED"
done
for sec in compile scaling; do
  M6_BENCH_OUT=m6/results/bench/before python3 -I m6/bench/m6_bench.py $B $sec > work/m6/before-$sec.log 2>&1 || echo "before $sec FAILED"
done
echo benches-done
bash m3/verify.sh > $L/verify.log 2>&1; echo "verify.sh exit $?"
VILI_NATIVE_FAR_BRANCHES=1 ./target/release/difftest corpus > $L/corpus-far-branches.log 2>&1; echo "far corpus exit $?"
./target/release/difftest oir 1000 61 > $L/oir-1000-61.log 2>&1; echo "oir exit $?"
./target/release/difftest oirmem 1000 62 > $L/oirmem-1000-62.log 2>&1; echo "oirmem exit $?"
./target/release/difftest sem 500 63 > $L/sem-500-63.log 2>&1; echo "sem exit $?"
cargo test --release -p codegen_native --test limits > $L/limits.log 2>&1; echo "limits exit $?"
cargo test -p oir --test opt > $L/oir-opt-tests.log 2>&1; echo "opt tests exit $?"
python3 -I m5.5/scripts/ci_local.py > $L/ci_local.log 2>&1; echo "ci_local exit $?"
echo all-finished
