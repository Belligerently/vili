#!/bin/bash
# M6.5: split the generated-code change from M6 to M6.5 into the code generation changes
# and the honouring of `#no_bounds_check` (which base/core use in 167 files). VARIANT is
# M6.5 built with the directive ignored (lower.rs/lower/stmt.rs: no_bc forced false); its
# OIR is byte-identical to M6's on 290 programs. Prints instructions retired (median of 3)
# and __text bytes for M6, VARIANT and M6.5 on the M6 workloads.
#   bash m6.5/scripts/attribution.sh M6_VILI VARIANT_VILI M65_VILI OUTDIR
set -u
M6="$1"; VAR="$2"; NEW="$3"; OUT="$4"; mkdir -p "$OUT"
ins() { for i in 1 2 3; do /usr/bin/time -l "$1" 2>&1 >/dev/null | awk '/instructions retired/{print $1}'; done | sort -n | sed -n 2p; }
txt() { size -m "$1" | awk '/Section __text/{print $3}'; }
printf "%-16s %12s %12s %12s %10s %10s %10s\n" workload "M6 Minstr" "variant" "M6.5" "M6 text" "variant" "M6.5"
for src in m6/workloads/pairs/*.odin m5/bench/runtime/RS*.odin; do
  w=$(basename "$src" .odin); row=()
  for v in "$M6" "$VAR" "$NEW"; do "$v" build "$src" -o "$OUT/$w" >/dev/null || exit 1; row+=("$(ins "$OUT/$w")" "$(txt "$OUT/$w")"); done
  printf "%-16s %12.0f %12.0f %12.0f %10s %10s %10s\n" "$w" "$(echo "${row[0]}/1000000" | bc -l)" "$(echo "${row[2]}/1000000" | bc -l)" "$(echo "${row[4]}/1000000" | bc -l)" "${row[1]}" "${row[3]}" "${row[5]}"
done
