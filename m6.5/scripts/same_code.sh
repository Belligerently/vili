#!/bin/bash
# Compare the native code two vili builds produce for every program of the run corpus
# (tests/odin/run, runtime, runtime_package, abi, package) and the benchmark programs:
# the object files must be byte-identical. Used to check changes meant to speed up the
# compiler without changing its output (M6.5).
#
#   bash m6.5/scripts/same_code.sh OLD_VILI NEW_VILI OUTDIR [BACKEND]
set -u
OLD="$1"; NEW="$2"; OUT="$3"; BE="${4:-native}"
mkdir -p "$OUT/old" "$OUT/new"
n=0; diff=0; fail=0
for src in tests/odin/run/*.odin tests/odin/runtime/*.odin tests/odin/abi/*.odin m5/bench/runtime/*.odin m6/workloads/pairs/*.odin work/m6bench/gen/*.odin; do
  [ -f "$src" ] || continue
  n=$((n+1))
  b="$(echo "$src" | tr '/' '_' | tr '.' '_')"
  "$OLD" build "$src" -o "$OUT/old/$b" --backend "$BE" --keep-obj >/dev/null 2>&1; r1=$?
  "$NEW" build "$src" -o "$OUT/new/$b" --backend "$BE" --keep-obj >/dev/null 2>&1; r2=$?
  if [ $r1 -ne $r2 ]; then echo "STATUS $src $r1 $r2"; fail=$((fail+1)); continue; fi
  [ $r1 -ne 0 ] && continue
  if ! cmp -s "$OUT/old/$b.o" "$OUT/new/$b.o"; then echo "DIFF $src"; diff=$((diff+1)); fi
done
for d in tests/odin/runtime_package/* tests/odin/package/*; do
  [ -d "$d" ] || continue
  n=$((n+1))
  b="$(echo "$d" | tr '/' '_' | tr '.' '_')"
  "$OLD" build "$d" -o "$OUT/old/$b" --backend "$BE" --keep-obj >/dev/null 2>&1; r1=$?
  "$NEW" build "$d" -o "$OUT/new/$b" --backend "$BE" --keep-obj >/dev/null 2>&1; r2=$?
  if [ $r1 -ne $r2 ]; then echo "STATUS $d $r1 $r2"; fail=$((fail+1)); continue; fi
  [ $r1 -ne 0 ] && continue
  if ! cmp -s "$OUT/old/$b.o" "$OUT/new/$b.o"; then echo "DIFF $d"; diff=$((diff+1)); fi
done
echo "programs=$n differing_objects=$diff status_mismatches=$fail"
[ $diff -eq 0 ] && [ $fail -eq 0 ]
