#!/usr/bin/env bash
# Build and test a real-world project with Vili, unmodified, after scripts/fetch-official.sh
# and scripts/fetch-corpus.sh PROJECT. Prints what passed; exits non-zero on failure.
#
#   scripts/project-check.sh odin-http         build examples/minimal, serve, send requests
#                                              (about 1 minute)
#   scripts/project-check.sh markdown-preview  run its six test packages with Vili and with
#                                              official, compare exit statuses (about 3 min)
#   scripts/project-check.sh ols               build ols, run its 1081 tests, and compare an
#                                              LSP session with official's build (about 5 min)
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
export ODIN_ROOT="$ROOT/third_party/odin"
VILI="$ROOT/target/release/vili"
ODIN="$ROOT/third_party/odin-release/odin-macos-arm64-nightly+2026-12-01/odin"
[ -x "$VILI" ] || cargo build --release --locked -p vili
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
case "${1:-}" in
  odin-http)
    "$VILI" build third_party/corpus/odin-http/examples/minimal -o "$WORK/minimal"
    "$WORK/minimal" > "$WORK/server.log" 2>&1 &
    pid=$!
    disown "$pid" # no "Killed" job report when it is stopped below
    # SIGKILL: after concurrent requests, the example's shutdown hangs with either compiler
    # (m7/results/projects/odin-http.md).
    trap 'kill -9 $pid 2>/dev/null; rm -rf "$WORK"' EXIT
    for _ in 1 2 3 4 5 6 7 8 9 10; do curl -s -o /dev/null --max-time 1 http://127.0.0.1:8080/ && break; sleep 0.5; done
    codes=$(for i in 1 2 3; do curl -s -o /dev/null -w "%{http_code} " --max-time 3 http://127.0.0.1:8080/; done)
    post=$(curl -s -o /dev/null -w "%{http_code}" --max-time 3 -X POST -d 'hello=world' http://127.0.0.1:8080/x)
    burst=$(seq 20 | xargs -P 10 -I{} curl -s -o /dev/null -w "%{http_code}\n" --max-time 5 http://127.0.0.1:8080/{} | sort | uniq -c | tr -s ' ')
    echo "GET: $codes POST: $post concurrent:$burst"
    [ "$codes" = "200 200 200 " ] && [ "$post" = 200 ] && [ "$(echo "$burst" | tr -d ' ')" = "20200" ] \
      && echo "odin-http: PASSED" || { echo "odin-http: FAILED"; exit 1; }
    ;;
  markdown-preview)
    bash m7/scripts/markdown_preview/run_tests.sh "$VILI" "$WORK/vili"
    bash m7/scripts/markdown_preview/run_tests.sh "$ODIN" "$WORK/official"
    bad=0
    for s in "$WORK"/vili/*.status; do
      p=$(basename "$s" .status)
      echo "$p: vili exit $(cat "$s"), official exit $(cat "$WORK/official/$p.status")"
      [ "$(cat "$s")" = 0 ] && [ "$(cat "$WORK/official/$p.status")" = 0 ] || bad=1
    done
    [ $bad -eq 0 ] && echo "markdown-preview: PASSED" || { echo "markdown-preview: FAILED"; exit 1; }
    ;;
  ols)
    SRC=third_party/corpus/ols
    # As ols's build.sh runs them (from another directory: see its note on `odin test`).
    mkdir -p "$WORK/t"
    (cd "$WORK/t" && OLS_BUILTIN_FOLDER="$ROOT/$SRC/builtin" "$VILI" test "$ROOT/$SRC/tests" -collection:src="$ROOT/$SRC/src" \
      -define:ODIN_TEST_FAIL_ON_BAD_MEMORY=true > "$WORK/ols-tests.txt" 2>&1) || { tail -5 "$WORK/ols-tests.txt"; echo "ols: tests FAILED"; exit 1; }
    tail -1 "$WORK/ols-tests.txt"
    bash m7/scripts/ols_lsp/run.sh "$WORK/lsp"
    echo "ols: PASSED"
    ;;
  *) echo "usage: scripts/project-check.sh odin-http|markdown-preview|ols" >&2; exit 2 ;;
esac
