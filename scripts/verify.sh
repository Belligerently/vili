#!/usr/bin/env bash
# Vili verification profiles. Run from a clone, after scripts/fetch-official.sh:
#
#   scripts/verify.sh quick    build, unit and integration tests, the regression corpus
#                              against the official compiler, a standard-library smoke
#                              check (about 15 minutes on an Apple M2)
#   scripts/verify.sh full     quick, plus the other build configurations, every random
#                              generator with fixed seeds, M7's structure-aware fuzzing, the
#                              full standard-library survey and the encoder check against
#                              llvm-mc (about 60-90 minutes; needs llvm-mc for `enc`)
#
# Logs go to $VERIFY_OUT (default work/verify-<profile>/). Every step prints ok or FAILED and
# the last line of its log; the script exits non-zero if any step failed. Seeds are fixed, so
# a failure reproduces with the command shown. Nothing here needs network access or
# privileges. Real-world projects are separate: scripts/project-check.sh.
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
profile=${1:-quick}
case "$profile" in quick|full) ;; *) echo "usage: scripts/verify.sh quick|full" >&2; exit 2 ;; esac
OUT=${VERIFY_OUT:-work/verify-$profile}
mkdir -p "$OUT"
export ODIN_ROOT="$ROOT/third_party/odin"
OFFICIAL="third_party/odin-release/odin-macos-arm64-nightly+2026-12-01/odin"
[ -x "$OFFICIAL" ] && [ -d "$ODIN_ROOT/core" ] || { echo "run scripts/fetch-official.sh first" >&2; exit 2; }
status=0
step() {
  local name=$1; shift
  local t0=$SECONDS
  echo "== $name: $*"
  if "$@" >"$OUT/$name.log" 2>&1; then
    echo "   ok in $((SECONDS - t0)) s ($(tail -1 "$OUT/$name.log" | cut -c1-150))"
  else
    echo "   FAILED in $((SECONDS - t0)) s (see $OUT/$name.log)"; status=1
  fi
}

step tools             bash -c 'rustc --version && cargo --version && clang --version | head -1 && '"'$OFFICIAL'"' version'
step build_release     cargo build --release --locked
step fmt               cargo fmt --all -- --check
step test_default      cargo test --release --workspace --locked
step corpus            ./target/release/difftest corpus
step stdlib_smoke      scripts/stdlib-smoke.sh

if [ "$profile" = full ]; then
  step clippy_default    cargo clippy --workspace --all-targets --locked --target-dir target/clippy -- -D warnings
  step native_only       bash -c 'cargo clippy -p vili --no-default-features --features native --all-targets --locked --target-dir target/cfg-native -- -D warnings && cargo test -p vili -p oir -p codegen_native --no-default-features --features vili/native --locked --target-dir target/cfg-native'
  step tree_native_only  bash -c '! cargo tree -p vili --no-default-features --features native -e normal --prefix none | grep -iE "cranelift|regalloc|llvm|gimli|wasmtime"'
  step frontend_only     cargo test -p vili -p oir --no-default-features --locked --target-dir target/nofeat
  step corpus_share_homes env VILI_NATIVE_SHARE_HOMES=1 ./target/release/difftest corpus
  step corpus_far_branches env VILI_NATIVE_FAR_BRANCHES=1 ./target/release/difftest corpus
  step gen               ./target/release/difftest gen 2100 2026
  step sem               ./target/release/difftest sem 300 2026
  step layout            ./target/release/difftest layout 300 2026
  step abi               ./target/release/difftest abi 400 77
  step oir               ./target/release/difftest oir 500 99
  step oirmem            ./target/release/difftest oirmem 200 7
  step unwind            ./target/release/difftest unwind
  step fuzz              ./target/release/difftest fuzz 60000 77
  step m7fuzz_valid      ./target/release/difftest m7fuzz 400 2
  step m7fuzz_invalid    ./target/release/difftest m7fuzz 400 4 --invalid
  if command -v llvm-mc >/dev/null || [ -x "$(brew --prefix llvm@22 2>/dev/null)/bin/llvm-mc" ]; then
    step enc             ./target/release/difftest enc 30000 1
  else
    echo "== enc: skipped (llvm-mc not found; install llvm@22 to run the encoder check)"
  fi
  step stdlib_survey     bash m7/scripts/stdlib_survey.sh "$OUT/stdlib_survey.tsv"
fi
echo "verification ($profile): $([ $status -eq 0 ] && echo PASSED || echo FAILED); logs in $OUT"
exit $status
