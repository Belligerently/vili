#!/bin/bash
# M5.5 rerun of the M5 §4.3 survey: full check of every core: package directory with Vili
# (`vili check DIR --runtime`; the directory is the initial package, so all of its
# declarations are checked). Vili's "Undefined entry point" error is ignored (a library
# package has no `main`). The official column is reused from the M5 survey (same official
# binary, same unmodified tree) unless OFFICIAL=1, which re-runs `odin check DIR -no-entry-point`.
# Usage: m5.5/scripts/core_check_survey.sh [OUT.tsv]
set -u
cd "$(dirname "$0")/../.."
O=third_party/odin-release/odin-macos-arm64-nightly+2026-12-01/odin
V=${VILI:-target/release/vili}
out=${1:-m5.5/results/stdlib/core_package_check.tsv}
m5=m5/results/realworld/core_package_check.tsv
one() {
  d=$1; p=${d#third_party/odin/}
  r=$( timeout 60 $V check "$d" --runtime 2>&1 | grep -v "Undefined entry point" | grep -m1 -E "Error|panicked|error:" )
  [ $? -ne 0 ] && [ -z "$r" ] && r=""
  if [ -z "$r" ]; then st=ok; elif echo "$r" | grep -q "\[unsupported\]"; then st=unsupported; elif echo "$r" | grep -q "\[syntax\]"; then st=syntax; else st=error; fi
  if [ "${OFFICIAL:-0}" = 1 ]; then
    timeout 120 $O check "$d" -no-entry-point >/dev/null 2>&1 && os=ok || os=fails
  else
    os=$(awk -F'\t' -v p="$p" '$1==p {print $3}' $m5)
  fi
  printf "%s\t%s\t%s\t%s\n" "$p" "$st" "$os" "$(echo "$r" | sed "s|$PWD/||" | cut -c1-220)"
}
export -f one; export O V m5 PWD
printf "package\tvili\tofficial_check_no_entry_point\tvili_first_diagnostic\n" > "$out"
find third_party/odin/core -name "*.odin" -not -path "*/tests/*" -not -path "*/example*" | xargs -n1 dirname | sort -u \
  | xargs -P 4 -I{} bash -c 'one "$@"' _ {} | sort >> "$out"
tail -n +2 "$out" | cut -f2,3 | sort | uniq -c
