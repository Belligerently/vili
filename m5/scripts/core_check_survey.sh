#!/bin/bash
# M5 §4.3: full check of every core: package directory with Vili (`vili check DIR --runtime`;
# the directory is the initial package, so all its declarations are checked) and with
# official (`odin check DIR -no-entry-point`). Vili's "Undefined entry point" error is
# ignored (Vili has no -no-entry-point). Output: m5/results/realworld/core_package_check.tsv
set -u
cd "$(dirname "$0")/../.."
O=third_party/odin-release/odin-macos-arm64-nightly+2026-12-01/odin
V=${VILI:-target/release/vili}
out=m5/results/realworld/core_package_check.tsv
printf "package\tvili\tofficial_check_no_entry_point\tvili_first_diagnostic\n" > $out
for d in $(find third_party/odin/core -name "*.odin" -not -path "*/tests/*" -not -path "*/example*" | xargs -n1 dirname | sort -u); do
  p=${d#third_party/odin/}
  r=$( (ulimit -v 4000000; timeout 60 $V check "$d" --runtime) 2>&1 | grep -v "Undefined entry point" | grep -m1 -E "Error|panicked" )
  if [ -z "$r" ]; then st=ok; elif echo "$r" | grep -q "\[unsupported\]"; then st=unsupported; elif echo "$r" | grep -q "Syntax Error"; then st=syntax; else st=error; fi
  timeout 120 $O check "$d" -no-entry-point >/dev/null 2>&1 && os=ok || os=fails
  printf "%s\t%s\t%s\t%s\n" "$p" "$st" "$os" "$(echo "$r" | sed "s|$PWD/||" | cut -c1-220)" >> $out
done
tail -n +2 $out | cut -f2,3 | sort | uniq -c
