#!/bin/bash
# M6.5 final verification on the release candidate (the working tree). Logs to
# m6.5/results/verification/ (machine paths replaced afterwards by sanitize step).
set -u
cd "$(dirname "$0")/../.."
L=m6.5/results/verification
mkdir -p "$L"
r() { local name=$1; shift; echo "== $name start $(date +%H:%M:%S)"; "$@" > "$L/$name.log" 2>&1; echo "== $name exit $? $(date +%H:%M:%S)"; }
r build_release cargo build --release
r verify bash m3/verify.sh
r corpus-far-branches env VILI_NATIVE_FAR_BRANCHES=1 ./target/release/difftest corpus
r gen-share-2100-2026 env VILI_NATIVE_SHARE_HOMES=1 ./target/release/difftest gen 2100 2026
r sem-share-500-653 env VILI_NATIVE_SHARE_HOMES=1 ./target/release/difftest sem 500 653
r oir-share-1000-651 env VILI_NATIVE_SHARE_HOMES=1 ./target/release/difftest oir 1000 651
r oir-1000-654 ./target/release/difftest oir 1000 654
r oirmem-1000-652 ./target/release/difftest oirmem 1000 652
r sem-500-655 ./target/release/difftest sem 500 655
r bench-check-pressure-share env VILI_NATIVE_SHARE_HOMES=1 ./target/release/difftest bench-check pressure 100000 3
r limits cargo test --release -p codegen_native --test limits
r oir-opt-tests cargo test -p oir --test opt
r cli-tests cargo test --release -p vili --test cli
r realworld bash m5.5/scripts/realworld.sh "$L/realworld.tsv" m5.5/results/realworld/targets.tsv
r ci_local python3 -I m5.5/scripts/ci_local.py work/m65/ci-export
echo all-finished
