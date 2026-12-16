#!/bin/bash
# M5: classify existing Odin programs (unmodified) against the official compiler.
# usage: classify_programs.sh OUT.tsv DIR_OR_FILE...
# For each target: official `odin build -o:none` (a directory, or a single file with -file);
# if official fails the target is "n/a" (not a standalone host program: odin-test packages,
# other targets, expected-error tests). Otherwise vili builds it (`--runtime`, native backend)
# and both executables run with a 10 s limit; stdout, stderr and exit status are compared.
# Categories: same | differs | vili-unsupported | vili-defect | vili-link | n/a | timeout-both
# | compiles (COMPILE_ONLY=1: interactive programs are built by both but not run)
set -u
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
ODIN="$ROOT/third_party/odin-release/odin-macos-arm64-nightly+2026-12-01/odin"
VILI="${VILI:-$ROOT/target/release/vili}"
OUT="$1"; shift
W="$ROOT/work/m5-classify"; mkdir -p "$W"
lim() { perl -e 'alarm shift; exec @ARGV or die' "$@"; }
printf 'target\tcategory\tdetail\n' > "$OUT"
for t in "$@"; do
  name=$(basename "$t" .odin)
  if [ -d "$t" ]; then oflag=(); else oflag=(-file); fi
  rm -f "$W/o.out" "$W/v.out"
  if ! "$ODIN" build "$t" ${oflag[@]+"${oflag[@]}"} -o:none -out:"$W/o.out" > "$W/o.err" 2>&1; then
    printf '%s\tn/a\t%s\n' "$t" "$(grep -m1 -E 'Error|error' "$W/o.err" | cut -c1-160 | tr '\t' ' ')" >> "$OUT"; continue
  fi
  if ! "$VILI" build "$t" --runtime -o "$W/v.out" > "$W/v.err" 2>&1; then
    line=$(grep -m1 -E 'Error|error' "$W/v.err" | tr '\t' ' ')
    case "$line" in
      *"[unsupported]"*) cat=vili-unsupported ;;
      *"Undefined symbols"*|*"linker command failed"*|*"ld:"*) cat=vili-link ;;
      *) cat=vili-defect ;;
    esac
    printf '%s\t%s\t%s\n' "$t" "$cat" "$(echo "$line" | sed "s|$ROOT/||g" | cut -c1-220)" >> "$OUT"; continue
  fi
  if [ -n "${COMPILE_ONLY:-}" ]; then
    printf '%s\tcompiles\tnot executed (interactive: window or server)\n' "$t" >> "$OUT"; continue
  fi
  (cd "$W" && lim 10 ./o.out > o.stdout 2> o.stderr; echo $? > o.rc)
  (cd "$W" && lim 10 ./v.out > v.stdout 2> v.stderr; echo $? > v.rc)
  if cmp -s "$W/o.stdout" "$W/v.stdout" && cmp -s "$W/o.stderr" "$W/v.stderr" && cmp -s "$W/o.rc" "$W/v.rc"; then
    if [ "$(cat "$W/o.rc")" = 142 ]; then cat=timeout-both; else cat=same; fi
    printf '%s\t%s\texit %s\n' "$t" "$cat" "$(cat "$W/o.rc")" >> "$OUT"
  else
    d=$(diff <(cat "$W/o.stdout" "$W/o.stderr"; echo "rc=$(cat "$W/o.rc")") <(cat "$W/v.stdout" "$W/v.stderr"; echo "rc=$(cat "$W/v.rc")") | head -4 | tr '\n\t' '| ' | cut -c1-220)
    printf '%s\tdiffers\t%s\n' "$t" "$d" >> "$OUT"
  fi
done
