#!/usr/bin/env bash
# Fetch the four real-world projects M7 measures, at their pinned commits, into
# third_party/corpus/ (ignored by git). They are used unmodified.
# Usage: scripts/fetch-corpus.sh [PROJECT...]   (default: all four)
# CORPUS_MIRROR=DIR clones DIR/<project> instead of GitHub (e.g. for an offline check).
# Works with macOS's bash 3.2.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
info() { # project -> "url commit"
  case "$1" in
    ols) echo "https://github.com/DanielGavin/ols.git d2d09b5ee6f0d1adcce8790a2614aeb2aa885fb6" ;;
    odin-http) echo "https://github.com/laytan/odin-http.git 5e301bef8fbee138548661a92104cb1529eb5e39" ;;
    markdown-preview) echo "https://github.com/pluk-inc/markdown-preview.git 8d17653ea280f099120c88e7115ba65ed29ef4da" ;;
    karl2d) echo "https://github.com/karl-zylinski/karl2d.git 0f9f6a33b00199949941dcc743728b709e36c9ba" ;;
    *) return 1 ;;
  esac
}
[ $# -eq 0 ] && set -- ols odin-http markdown-preview karl2d
mkdir -p "$ROOT/third_party/corpus"
for p in "$@"; do
  read -r url rev <<< "$(info "$p")" || { echo "unknown project: $p" >&2; exit 1; }
  dir="$ROOT/third_party/corpus/$p"
  if [ ! -d "$dir/.git" ]; then
    src="$url"
    [ -n "${CORPUS_MIRROR:-}" ] && src="$CORPUS_MIRROR/$p"
    git clone --quiet "$src" "$dir"
  fi
  git -C "$dir" checkout --quiet "$rev"
  [ -z "$(git -C "$dir" status --porcelain)" ] || { echo "$p has local changes; M7's results assume it is unmodified" >&2; exit 1; }
  echo "$p: $(git -C "$dir" rev-parse --short HEAD) (unmodified)"
done
