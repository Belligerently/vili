#!/usr/bin/env bash
# `vili check DIR --runtime` on every package of scripts/stdlib-smoke.txt (every declaration
# checked). A package fails on any diagnostic other than the missing entry point.
#   scripts/stdlib-smoke.sh [VILI]     (default target/release/vili; needs third_party/odin)
set -u
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
VILI=${1:-target/release/vili}
export ODIN_ROOT="${ODIN_ROOT:-$ROOT/third_party/odin}"
bad=0; n=0
while read -r p; do
  case "$p" in ''|\#*) continue ;; esac
  n=$((n + 1))
  r=$(timeout 120 "$VILI" check "$ODIN_ROOT/$p" --runtime 2>&1 | grep -v "Undefined entry point" | grep -m1 -E "Error|panicked")
  if [ -n "$r" ]; then echo "FAIL $p: $r"; bad=$((bad + 1)); else echo "ok   $p"; fi
done < scripts/stdlib-smoke.txt
echo "standard-library smoke: $((n - bad)) of $n packages accepted"
[ $bad -eq 0 ]
