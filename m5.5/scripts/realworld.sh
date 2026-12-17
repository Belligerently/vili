#!/bin/bash
# M5.5 step 6: evaluate unmodified programs and test packages under official Odin
# dev-2026-12 and Vili.
# usage: realworld.sh OUT.tsv TARGETS.tsv
# TARGETS.tsv lines: TARGET<TAB>MODE<TAB>FLAGS (FLAGS: Odin options for both compilers;
# @ROOT@ is the repository root). Lines starting with '#' are ignored.
# MODE:
#   run    build with both (official: -o:none), run both with a 10 s limit, compare stdout,
#          stderr and exit status
#   build  build with both; not run (windows, servers, programs reading input)
#   check  check with both
#   test   official `odin test -o:none` vs `vili test`: exit status and the numbers of
#          passing and failing tests
# Categories:
#   n/a              official rejects the target (or fails to build it), and so does Vili
#   vili-accepts     official rejects the target, Vili accepts it (a missing diagnostic)
#   same | differs | timeout-both | compiles | checks | tests-same | tests-differ
#   vili-unsupported Vili reports an unsupported feature
#   vili-rejects     Vili reports another error: an incorrect rejection
#   vili-ice         internal compiler error, or Vili killed by a signal
#   vili-link        Vili's executable failed to link
#   vili-option      Vili does not support a command-line option the target uses
set -u
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
ODIN="$ROOT/third_party/odin-release/odin-macos-arm64-nightly+2026-12-01/odin"
VILI="${VILI:-$ROOT/target/release/vili}"
# VILI_ODIN_ROOT: ODIN_ROOT for Vili only (an installed release candidate has no vendor/;
# the official compiler keeps its own library tree, so ODIN_ROOT itself must stay unset).
VCMD=("$VILI")
if [ -n "${VILI_ODIN_ROOT:-}" ]; then VCMD=(env "ODIN_ROOT=$VILI_ODIN_ROOT" "$VILI"); fi
[ -z "${ODIN_ROOT:-}" ] || { echo "unset ODIN_ROOT (it would change the official compiler's libraries); use VILI_ODIN_ROOT" >&2; exit 2; }
OUT="$1"; TARGETS="$2"
W="$ROOT/work/m55-realworld"; mkdir -p "$W"
lim() { perl -e 'alarm shift; exec @ARGV or die' "$@"; }
first_error() { grep -m1 -E 'Error|error|panicked|warning: unused' "$1" | sed "s|$ROOT/||g" | tr '\t' ' ' | cut -c1-220; }
vili_failure() { # $1 = stderr file, $2 = exit status
  local line; line=$(first_error "$1")
  if grep -q -m1 -E '^vili: (unknown or unsupported option|-[a-z-]+:.* is not supported)' "$1"; then echo "vili-option	$(grep -m1 -E '^vili: (unknown or unsupported option|-[a-z-]+:.* is not supported)' "$1" | cut -c1-200)"; return; fi
  if [ "$2" -gt 128 ]; then echo "vili-ice	killed by signal $(($2 - 128)): $line"; return; fi
  case "$line" in
    *"[internal-error]"*|*panicked*|*"internal compiler error"*) echo "vili-ice	$line" ;;
    *"[unsupported]"*|*"not supported by Vili"*) echo "vili-unsupported	$line" ;;
    *"Undefined symbols"*|*"linker command failed"*|*"ld:"*|*"linking failed"*) echo "vili-link	$(grep -m1 -E 'Undefined|ld:' "$1" | cut -c1-200)" ;;
    *) echo "vili-rejects	$line" ;;
  esac
}
# Official test summary: "Finished N tests in ... All tests were successful." or
# "... M tests? failed." -> "N M"
odin_counts() {
  local n m
  n=$(grep -m1 -oE 'Finished [0-9]+ tests?' "$1" | grep -oE '[0-9]+')
  m=$(grep -m1 -oE '[0-9]+ tests? failed' "$1" | grep -oE '^[0-9]+')
  echo "${n:-?} ${m:-0}"
}
vili_counts() {
  local p f
  p=$(grep -m1 -oE '\[vili test\] [0-9]+ passed, [0-9]+ failed' "$1" | grep -oE '[0-9]+' | head -1)
  f=$(grep -m1 -oE '\[vili test\] [0-9]+ passed, [0-9]+ failed' "$1" | grep -oE '[0-9]+' | tail -1)
  if [ -z "$p" ]; then echo "? ?"; else echo "$((p + f)) $f"; fi
}
printf 'target\tmode\tcategory\tdetail\n' > "$OUT"
while IFS=$'\t' read -r t mode flags; do
  case "$t" in ''|'#'*) continue ;; esac
  # The root is substituted shell-quoted: the project path may contain spaces (runs 1-3
  # split `-collection:src=@ROOT@/...` in two, so official rejected those targets).
  flags=${flags//@ROOT@/$(printf %q "$ROOT")}
  # Shell words, quotes honoured (the flags come from our targets file, derived from
  # upstream's run.sh, e.g. "-define:DEFINE_SPACED=a b").
  eval "fl=($flags)"
  [ -d "$ROOT/$t" ] || fl+=(-file)
  rm -f "$W"/o.out "$W"/v.out "$W"/*.stdout "$W"/*.stderr
  rec() { printf '%s\t%s\t%s\n' "$t" "$mode" "$1" >> "$OUT"; }
  # Official rejected the target: does Vili reject it as well? ($1 = Vili's command)
  both() {
    local e; e=$(first_error "$W/o.err")
    if (cd "$W" && lim 600 "${VCMD[@]}" "$@" > v.err 2>&1); then rec "vili-accepts	official: $e"; else rec "n/a	$e"; fi
  }
  case "$mode" in
    check)
      if ! (cd "$W" && lim 300 "$ODIN" check "$ROOT/$t" ${fl[@]+"${fl[@]}"} > o.err 2>&1); then both check "$ROOT/$t" ${fl[@]+"${fl[@]}"}; continue; fi
      (cd "$W" && lim 300 "${VCMD[@]}" check "$ROOT/$t" ${fl[@]+"${fl[@]}"} > v.err 2>&1); rc=$?
      if [ $rc = 0 ]; then rec "checks	"; else rec "$(vili_failure "$W/v.err" $rc)"; fi ;;
    run|build)
      if ! (cd "$W" && lim 600 "$ODIN" build "$ROOT/$t" ${fl[@]+"${fl[@]}"} -o:none -out:"$W/o.out" > o.err 2>&1); then both build "$ROOT/$t" ${fl[@]+"${fl[@]}"} -out:"$W/v.out"; continue; fi
      (cd "$W" && lim 600 "${VCMD[@]}" build "$ROOT/$t" ${fl[@]+"${fl[@]}"} -out:"$W/v.out" > v.err 2>&1); rc=$?
      if [ $rc != 0 ]; then rec "$(vili_failure "$W/v.err" $rc)"; continue; fi
      if [ "$mode" = build ]; then rec "compiles	not executed (interactive)"; continue; fi
      (cd "$W" && lim 10 ./o.out < /dev/null > o.stdout 2> o.stderr; echo $? > o.rc)
      (cd "$W" && lim 10 ./v.out < /dev/null > v.stdout 2> v.stderr; echo $? > v.rc)
      if cmp -s "$W/o.stdout" "$W/v.stdout" && cmp -s "$W/o.stderr" "$W/v.stderr" && cmp -s "$W/o.rc" "$W/v.rc"; then
        if [ "$(cat "$W/o.rc")" = 142 ]; then rec "timeout-both	"; else rec "same	exit $(cat "$W/o.rc")"; fi
      else
        rec "differs	$(diff <(cat "$W/o.stdout" "$W/o.stderr"; echo "rc=$(cat "$W/o.rc")") <(cat "$W/v.stdout" "$W/v.stderr"; echo "rc=$(cat "$W/v.rc")") | head -4 | tr '\n\t' '| ' | cut -c1-220)"
      fi ;;
    test)
      (cd "$W" && lim 600 "$ODIN" test "$ROOT/$t" ${fl[@]+"${fl[@]}"} -o:none -out:"$W/o.out" > o.stdout 2> o.stderr); orc=$?
      if ! grep -q 'Finished [0-9]* test' "$W/o.stdout" "$W/o.stderr"; then
        cp "$W/o.stderr" "$W/o.err"
        (cd "$W" && lim 600 "${VCMD[@]}" test "$ROOT/$t" ${fl[@]+"${fl[@]}"} -out:"$W/v.out" > v.stdout 2> v.stderr)
        if grep -q '\[vili test\] [0-9]* passed' "$W/v.stdout"; then rec "vili-accepts	official: $(first_error "$W/o.err")"; else rec "n/a	official: $(first_error "$W/o.err")"; fi
        continue
      fi
      (cd "$W" && lim 600 "${VCMD[@]}" test "$ROOT/$t" ${fl[@]+"${fl[@]}"} -out:"$W/v.out" > v.stdout 2> v.stderr); vrc=$?
      if ! grep -q '\[vili test\] [0-9]* passed' "$W/v.stdout"; then rec "$(vili_failure "$W/v.stderr" $vrc)"; continue; fi
      oc=$(odin_counts <(cat "$W/o.stdout" "$W/o.stderr")); vc=$(vili_counts "$W/v.stdout")
      if [ "$oc" = "$vc" ] && [ $((orc != 0)) = $((vrc != 0)) ]; then rec "tests-same	tests/failed: $oc; exit $orc"
      else rec "tests-differ	official tests/failed: $oc exit $orc; vili: $vc exit $vrc"; fi ;;
  esac
done < "$TARGETS"
