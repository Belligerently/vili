#!/bin/bash
# M7 standard-library survey: check every directory of `core` that holds .odin files with
# both compilers. A stricter successor of m5.5/scripts/core_check_survey.sh (same
# directories and commands), which counted a failing run without a recognised diagnostic as
# `ok`; here the exit status decides, and crashes and time-outs have their own categories.
#
#   m7/scripts/stdlib_survey.sh OUT.tsv            (VILI=path, default target/release/vili)
#
# Vili:     `vili check DIR --runtime` (DIR is the initial package: every declaration is
#           checked). "Undefined entry point" is ignored: a library package has no `main`.
# Official: `odin check DIR -no-entry-point`.
# Vili categories: ok, unsupported, syntax, error (a checker error), internal (a panic, or a
#   failure without a diagnostic), hang (no result in 60 s).
# Official: ok or fails. A Vili error on a package official accepts is a wrong rejection.
set -u
cd "$(dirname "$0")/../.."
O=third_party/odin-release/odin-macos-arm64-nightly+2026-12-01/odin
V=${VILI:-target/release/vili}
export ODIN_ROOT="$PWD/third_party/odin"
out=${1:?usage: stdlib_survey.sh OUT.tsv}
one() {
  d=$1; p=${d#third_party/odin/}
  all=$(timeout 60 "$V" check "$d" --runtime 2>&1); s=$?
  r=$(printf '%s\n' "$all" | grep -v "Undefined entry point" | grep -m1 -E "Error|panicked|error:")
  if [ $s -eq 124 ]; then st=hang
  elif printf '%s' "$all" | grep -q "panicked"; then st=internal
  elif [ -z "$r" ]; then
    if [ $s -eq 0 ] || printf '%s' "$all" | grep -q "Undefined entry point"; then st=ok; else st=internal; r=$(printf '%s' "$all" | head -1); fi
  elif printf '%s' "$r" | grep -q "\[unsupported\]"; then st=unsupported
  elif printf '%s' "$r" | grep -q "\[syntax\]"; then st=syntax
  else st=error; fi
  timeout 120 "$O" check "$d" -no-entry-point >/dev/null 2>&1 && os=ok || os=fails
  printf "%s\t%s\t%s\t%s\n" "$p" "$st" "$os" "$(printf '%s' "$r" | sed "s|$PWD/||g" | cut -c1-220)"
}
export -f one; export O V PWD
printf "package\tvili\tofficial_check_no_entry_point\tvili_first_diagnostic\n" > "$out"
find third_party/odin/core -name "*.odin" -not -path "*/tests/*" -not -path "*/example*" | xargs -n1 dirname | sort -u \
  | xargs -P 4 -I{} bash -c 'one "$@"' _ {} | sort >> "$out"
tail -n +2 "$out" | cut -f2,3 | sort | uniq -c
