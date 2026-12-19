#!/bin/bash
# M3 final verification: every check of m2/verify.sh (unchanged, so results stay
# comparable with M2 and M3A) plus the M3B generators (layout probes, semantic programs, OIR memory with
# multi-result and sret calls). Logs in $VERIFY_OUT (default work/verify-m3/; the logs for
# the M3 report are kept in m3/results/m3-verification/). Run from the project root:
#   bash m3/verify.sh
# Seeds are fixed so every run is reproducible. Nothing here needs network access,
# privileges or tools beyond those installed in M0 (llvm@22's llvm-mc, hyperfine).
set -u
cd "$(dirname "$0")/.."
OUT=${VERIFY_OUT:-work/verify-m3}
mkdir -p "$OUT"
status=0
step() {
  local name=$1; shift
  echo "== $name: $*"
  if "$@" >"$OUT/$name.log" 2>&1; then echo "   ok ($(tail -1 "$OUT/$name.log" | cut -c1-160))"; else echo "   FAILED (see $OUT/$name.log)"; status=1; fi
}

# 1. Workspace checks in the three configurations (separate target dirs so the release
#    binaries used below are never replaced by a reduced build).
step fmt                cargo fmt --all -- --check
step clippy_default     cargo clippy --workspace --all-targets --target-dir target/clippy -- -D warnings
step test_default       cargo test --workspace --target-dir target/clippy
step clippy_native_only cargo clippy -p vili --no-default-features --features native --all-targets --target-dir target/cfg-native -- -D warnings
step test_native_only   cargo test -p vili -p oir -p codegen_native --no-default-features --features vili/native --target-dir target/cfg-native
step clippy_difftest_native_only cargo clippy -p difftest --no-default-features --all-targets --target-dir target/cfg-native -- -D warnings
step clippy_frontend_only cargo clippy -p vili -p oir --no-default-features --all-targets --target-dir target/nofeat -- -D warnings
step test_frontend_only cargo test -p vili -p oir --no-default-features --target-dir target/nofeat
step tree_native_only   bash -c 'cargo tree -p vili --no-default-features --features native -e normal --prefix none | sort -u; ! cargo tree -p vili --no-default-features --features native -e normal --prefix none | grep -iE "cranelift|regalloc|llvm|gimli|wasmtime"'
step native_only_binary bash -c 'cargo build --release -p vili --no-default-features --features native --target-dir target/cfg-native && target/cfg-native/release/vili --backends && target/cfg-native/release/vili build tests/odin/run/070_recursion.odin -o work/native-only-070 && ./work/native-only-070 | head -3 && otool -l work/native-only-070 | grep -c LC_ && ! target/cfg-native/release/vili build tests/odin/run/070_recursion.odin -o work/x --backend cranelift'

# 2. Release binaries for the differential runs.
step build_release      cargo build --release

# 3. Differential and randomized testing (all backends compiled into vili/difftest).
step corpus             ./target/release/difftest corpus
step corpus_share_homes env VILI_NATIVE_SHARE_HOMES=1 ./target/release/difftest corpus   # M6.5: home sharing in every function
step gen                ./target/release/difftest gen 2100 2026
step abi                ./target/release/difftest abi 400 77
step oir                ./target/release/difftest oir 500 99
step enc_1              ./target/release/difftest enc 30000 1
step enc_2              ./target/release/difftest enc 30000 2
step enc_3              ./target/release/difftest enc 30000 3
step unwind             ./target/release/difftest unwind
step fuzz               ./target/release/difftest fuzz 60000 77
# M3B generators.
step layout             ./target/release/difftest layout 300 2026
step oirmem             ./target/release/difftest oirmem 200 7
step sem                ./target/release/difftest sem 300 2026
for k in small large branch arith float call pressure; do
  step "bench_check_$k" ./target/release/difftest bench-check "$k" 100000 1
done
echo "verification status: $status"
exit $status
