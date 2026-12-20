#!/bin/bash
# M7.5 revision of m5.5/scripts/realworld.sh (that script and its results are kept as they
# were). Changes, from the M7.5 review of the harness:
# - working directory: each target runs from the root of its repository
#   (third_party/odin, or third_party/corpus/NAME), as upstream CI runs `odin test` from
#   its checkout and ols's tests expect; the M5.5 script ran everything in work/, so tests
#   that open files relative to the working directory failed with both compilers or only
#   one. Executables still go to work/ (-out:).
# - libraries: Vili's ODIN_ROOT is the official release directory by default (its base/
#   and core/ are identical to third_party/odin's; it also has `odin`, which
#   tests/core/sys/{kqueue,posix} start as ODIN_ROOT/odin to build their C-layout probes).
# - tests: the names of the failing tests are compared as well as the counts (official's
#   " - pkg.name" summary lines, Vili's "pkg.name ... FAILED"); -define:ODIN_TEST_FANCY=false
#   for both, so official's summary is plain text.
# - failure counts: official's output was read through a process substitution twice, so the
#   second read (the number of failed tests) always saw nothing and recorded 0 (the M7 report
#   put three such differences down to the harness missing official's count). The combined
#   output is now a file.
# - executable location: `odin test` writes the test executable into the working directory;
#   ols's tests look for `builtin` next to the executable. In test mode both executables are
#   written to the target's working directory as .m75-official-test / .m75-vili-test and
#   deleted after the run.
# - tests/issues targets run from tests/issues/build, as upstream's run.sh does (that
#   directory is git-ignored upstream); their flags name output files relative to it.
# - ODIN_TEST_FANCY=false is added only when the target's flags do not set it (official
#   refuses a constant defined twice; run 1 lost test_issue_split_globals to this).
# - a compiler or test killed by the time limit (exit 142, SIGALRM) is "vili-timeout", not
#   a crash.
# - (after run 2) a refusal of several input packages ("vili: more than one input path",
#   documented in KNOWN-LIMITATIONS) is "vili-option"; it fell through to "vili-rejects"
#   with an empty detail (test_pr_7848/pkg_b). A failure without an error line now records
#   the first line of output.
# - side effects: `git status --porcelain` of every repository before and after the run;
#   files the tests create are listed in OUT.sideeffects (and not deleted).
# usage: realworld.sh OUT.tsv TARGETS.tsv
# TARGETS.tsv lines: TARGET<TAB>MODE<TAB>FLAGS (FLAGS: Odin options for both compilers;
# @ROOT@ is the repository root). Lines starting with '#' are ignored.
# MODE:
#   run    build with both (official: -o:none), run both with a 10 s limit, compare stdout,
#          stderr and exit status
#   build  build with both; not run (windows, servers, programs reading input)
#   check  check with both
#   test   official `odin test -o:none` vs `vili test`: exit status, the numbers of
#          passing and failing tests, and which tests fail
# Categories:
#   n/a              official rejects the target (or fails to build it), and so does Vili
#   vili-accepts     official rejects the target, Vili accepts it (a missing diagnostic)
#   same | differs | timeout-both | compiles | checks | tests-same | tests-differ
#   vili-unsupported Vili reports an unsupported feature
#   vili-rejects     Vili reports another error: an incorrect rejection
#   vili-ice         internal compiler error, or Vili killed by a signal
#   vili-link        Vili's executable failed to link
#   vili-option      Vili does not support a command-line option the target uses
#   vili-timeout     Vili, or its test executable, exceeded the time limit
set -u
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
ODIN="$ROOT/third_party/odin-release/odin-macos-arm64-nightly+2026-12-01/odin"
VILI="${VILI:-$ROOT/target/release/vili}"
RELEASE="$(dirname "$ODIN")"
VILI_ODIN_ROOT="${VILI_ODIN_ROOT-$RELEASE}"
# VILI_ODIN_ROOT: ODIN_ROOT for Vili only (an installed release candidate has no vendor/;
# the official compiler keeps its own library tree, so ODIN_ROOT itself must stay unset).
VCMD=("$VILI")
if [ -n "${VILI_ODIN_ROOT:-}" ]; then VCMD=(env "ODIN_ROOT=$VILI_ODIN_ROOT" "$VILI"); fi
[ -z "${ODIN_ROOT:-}" ] || { echo "unset ODIN_ROOT (it would change the official compiler's libraries); use VILI_ODIN_ROOT" >&2; exit 2; }
OUT="$1"; TARGETS="$2"
W="$ROOT/work/m75-realworld"; mkdir -p "$W"
REPOS=("$ROOT/third_party/odin" "$ROOT"/third_party/corpus/*)
status_all() { for r in "${REPOS[@]}"; do [ -d "$r/.git" ] && git -C "$r" status --porcelain --untracked-files=all | sed "s|^|$(basename "$r"): |"; done; }
status_all > "$W/status.before"
# The repository a target belongs to: its working directory.
mkdir -p "$ROOT/third_party/odin/tests/issues/build"
repo_of() { case "$1" in third_party/odin/tests/issues/*) echo "$ROOT/third_party/odin/tests/issues/build" ;; third_party/corpus/*) echo "$ROOT/$(echo "$1" | cut -d/ -f1-3)" ;; third_party/odin/*) echo "$ROOT/third_party/odin" ;; *) echo "$ROOT" ;; esac; }
lim() { perl -e 'alarm shift; exec @ARGV or die' "$@"; }
first_error() { grep -m1 -E 'Error|error|panicked|warning: unused' "$1" | sed "s|$ROOT/||g" | tr '\t' ' ' | cut -c1-220; }
vili_failure() { # $1 = stderr file, $2 = exit status
  local line; line=$(first_error "$1")
  [ -n "$line" ] || line=$(head -1 "$1" | sed "s|$ROOT/||g" | tr '\t' ' ' | cut -c1-220)
  local opt='^vili: (unknown or unsupported option|-[a-z-]+:.* is not supported|more than one input path)'
  if grep -q -m1 -E "$opt" "$1"; then echo "vili-option	$(grep -m1 -E "$opt" "$1" | sed "s|$ROOT/||g" | cut -c1-200)"; return; fi
  if [ "$2" = 142 ]; then echo "vili-timeout	time limit: $line"; return; fi
  if [ "$2" -gt 128 ]; then echo "vili-ice	killed by signal $(($2 - 128)): $line"; return; fi
  case "$line" in
    *"[internal-error]"*|*panicked*|*"internal compiler error"*) echo "vili-ice	$line" ;;
    *"[unsupported]"*|*"not supported by Vili"*) echo "vili-unsupported	$line" ;;
    *"Undefined symbols"*|*"linker command failed"*|*"ld:"*|*"linking failed"*) echo "vili-link	$(grep -m1 -E 'Undefined|ld:' "$1" | cut -c1-200)" ;;
    *) echo "vili-rejects	$line" ;;
  esac
}
# Failing tests: official's summary lines " - pkg.name<TAB>message", Vili's
# "[vili test] pkg.name ... FAILED"; sorted, comma-separated.
odin_failed() { grep -E '^ - [A-Za-z0-9_]+\.[A-Za-z0-9_]+' "$1" | sed -E 's/^ - ([A-Za-z0-9_.]+).*/\1/' | sort | paste -sd, -; }
vili_failed() { grep -E '^\[vili test\] [A-Za-z0-9_.]+ \.\.\. FAILED' "$1" | sed -E 's/^\[vili test\] ([A-Za-z0-9_.]+) .*/\1/' | sort | paste -sd, -; }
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
  CWD=$(repo_of "$t")
  rm -f "$W"/o.out "$W"/v.out "$W"/*.stdout "$W"/*.stderr
  rec() { printf '%s\t%s\t%s\n' "$t" "$mode" "$1" >> "$OUT"; }
  # Official rejected the target: does Vili reject it as well? ($1 = Vili's command)
  both() {
    local e; e=$(first_error "$W/o.err")
    if (cd "$CWD" && lim 600 "${VCMD[@]}" "$@" > "$W/v.err" 2>&1); then rec "vili-accepts	official: $e"; else rec "n/a	$e"; fi
  }
  case "$mode" in
    check)
      if ! (cd "$CWD" && lim 300 "$ODIN" check "$ROOT/$t" ${fl[@]+"${fl[@]}"} > "$W/o.err" 2>&1); then both check "$ROOT/$t" ${fl[@]+"${fl[@]}"}; continue; fi
      (cd "$CWD" && lim 300 "${VCMD[@]}" check "$ROOT/$t" ${fl[@]+"${fl[@]}"} > "$W/v.err" 2>&1); rc=$?
      if [ $rc = 0 ]; then rec "checks	"; else rec "$(vili_failure "$W/v.err" $rc)"; fi ;;
    run|build)
      if ! (cd "$CWD" && lim 600 "$ODIN" build "$ROOT/$t" ${fl[@]+"${fl[@]}"} -o:none -out:"$W/o.out" > "$W/o.err" 2>&1); then both build "$ROOT/$t" ${fl[@]+"${fl[@]}"} -out:"$W/v.out"; continue; fi
      (cd "$CWD" && lim 600 "${VCMD[@]}" build "$ROOT/$t" ${fl[@]+"${fl[@]}"} -out:"$W/v.out" > "$W/v.err" 2>&1); rc=$?
      if [ $rc != 0 ]; then rec "$(vili_failure "$W/v.err" $rc)"; continue; fi
      if [ "$mode" = build ]; then rec "compiles	not executed (interactive)"; continue; fi
      (cd "$CWD" && lim 10 "$W/o.out" < /dev/null > "$W/o.stdout" 2> "$W/o.stderr"; echo $? > "$W/o.rc")
      (cd "$CWD" && lim 10 "$W/v.out" < /dev/null > "$W/v.stdout" 2> "$W/v.stderr"; echo $? > "$W/v.rc")
      if cmp -s "$W/o.stdout" "$W/v.stdout" && cmp -s "$W/o.stderr" "$W/v.stderr" && cmp -s "$W/o.rc" "$W/v.rc"; then
        if [ "$(cat "$W/o.rc")" = 142 ]; then rec "timeout-both	"; else rec "same	exit $(cat "$W/o.rc")"; fi
      else
        rec "differs	$(diff <(cat "$W/o.stdout" "$W/o.stderr"; echo "rc=$(cat "$W/o.rc")") <(cat "$W/v.stdout" "$W/v.stderr"; echo "rc=$(cat "$W/v.rc")") | head -4 | tr '\n\t' '| ' | cut -c1-220)"
      fi ;;
    test)
      OX="$CWD/.m75-official-test"; VX="$CWD/.m75-vili-test"
      FANCY=(); case " ${fl[*]-} " in *ODIN_TEST_FANCY*) ;; *) FANCY=(-define:ODIN_TEST_FANCY=false) ;; esac
      (cd "$CWD" && lim 600 "$ODIN" test "$ROOT/$t" ${fl[@]+"${fl[@]}"} ${FANCY[@]+"${FANCY[@]}"} -o:none -out:"$OX" > "$W/o.stdout" 2> "$W/o.stderr"); orc=$?
      rm -rf "$OX" "$OX.dSYM"
      if ! grep -q 'Finished [0-9]* test' "$W/o.stdout" "$W/o.stderr"; then
        cp "$W/o.stderr" "$W/o.err"
        (cd "$CWD" && lim 600 "${VCMD[@]}" test "$ROOT/$t" ${fl[@]+"${fl[@]}"} -out:"$VX" > "$W/v.stdout" 2> "$W/v.stderr")
        rm -rf "$VX"
        if grep -q '\[vili test\] [0-9]* passed' "$W/v.stdout"; then rec "vili-accepts	official: $(first_error "$W/o.err")"; else rec "n/a	official: $(first_error "$W/o.err")"; fi
        continue
      fi
      (cd "$CWD" && lim 600 "${VCMD[@]}" test "$ROOT/$t" ${fl[@]+"${fl[@]}"} -out:"$VX" > "$W/v.stdout" 2> "$W/v.stderr"); vrc=$?
      rm -rf "$VX"
      if ! grep -q '\[vili test\] [0-9]* passed' "$W/v.stdout"; then rec "$(vili_failure "$W/v.stderr" $vrc)"; continue; fi
      cat "$W/o.stdout" "$W/o.stderr" > "$W/o.all"
      oc=$(odin_counts "$W/o.all"); vc=$(vili_counts "$W/v.stdout")
      of=$(odin_failed "$W/o.all"); vf=$(vili_failed "$W/v.stdout")
      if [ "$oc" = "$vc" ] && [ "$of" = "$vf" ] && [ $((orc != 0)) = $((vrc != 0)) ]; then rec "tests-same	tests/failed: $oc; exit $orc; failing: ${of:--}"
      else rec "tests-differ	official tests/failed: $oc exit $orc failing: ${of:--}; vili: $vc exit $vrc failing: ${vf:--}"; fi
      # Logs of test targets, for review (work/ is not published: it has local paths).
      mkdir -p "$W/logs"; n=$(echo "$t" | tr '/' '_')
      cat "$W/o.stdout" "$W/o.stderr" > "$W/logs/$n.official"; cat "$W/v.stdout" "$W/v.stderr" > "$W/logs/$n.vili" ;;
  esac
done < "$TARGETS"
status_all > "$W/status.after"
diff "$W/status.before" "$W/status.after" | grep '^>' | sed 's/^> //' > "$OUT.sideeffects"
