#!/usr/bin/env bash
# M7 functional check of ols (pinned in third_party/corpus/ols, unmodified): build it with
# the official compiler and with Vili, drive both over LSP with the same session
# (lsp_drive.py), and compare the normalized responses.
#
# Usage: m7/scripts/ols_lsp/run.sh [OUT_DIR]   (from the repository root)
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"
OUT="${1:-$ROOT/m7/results/ols_lsp}"
ODIN="$ROOT/third_party/odin-release/odin-macos-arm64-nightly+2026-12-01/odin"
VILI="$ROOT/target/release/vili"
SRC="$ROOT/third_party/corpus/ols/src"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$OUT"
"$ODIN" build "$SRC" -collection:src="$SRC" -out:"$WORK/ols_official"
ODIN_ROOT="$ROOT/third_party/odin" "$VILI" build "$SRC" -collection:src="$SRC" -out:"$WORK/ols_vili"
for k in 1 2 3; do
	python3 -I "$ROOT/m7/scripts/ols_lsp/lsp_drive.py" "$WORK/ols_official" "$ROOT/m7/scripts/ols_lsp/ws" "$ROOT/third_party/odin" "$ROOT/third_party/corpus/ols/builtin" > "$OUT/official_$k.json"
	python3 -I "$ROOT/m7/scripts/ols_lsp/lsp_drive.py" "$WORK/ols_vili" "$ROOT/m7/scripts/ols_lsp/ws" "$ROOT/third_party/odin" "$ROOT/third_party/corpus/ols/builtin" > "$OUT/vili_$k.json"
done
status=0
for k in 1 2 3; do
	if cmp -s "$OUT/official_1.json" "$OUT/official_$k.json" && cmp -s "$OUT/official_1.json" "$OUT/vili_$k.json"; then
		echo "run $k: identical"
	else
		echo "run $k: DIFFERENT"; diff "$OUT/official_1.json" "$OUT/vili_$k.json" | head -40 || true; status=1
	fi
done
exit $status
