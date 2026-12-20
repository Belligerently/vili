#!/usr/bin/env bash
# Fetch and verify what Vili is tested against, into third_party/ (ignored by git):
#   third_party/odin/          upstream Odin source, tag dev-2026-12 (commit 709b1cf), for
#                              base:/core: (ODIN_ROOT) and the upstream tests;
#   third_party/odin-release/  the official release binary dev-2026-12, the oracle of every
#                              differential test (checked against its SHA-256).
# Run from anywhere: scripts/fetch-official.sh
# Network: github.com (git clone, release download), unless already present.
# ODIN_GIT_URL overrides the clone source (e.g. a local mirror); ODIN_RELEASE_TARBALL names a
# tarball already on disk instead of downloading it.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
TAG=dev-2026-12
COMMIT=709b1cf510c95f4890976aae2f57e06e2efde230
TARBALL=odin-macos-arm64-dev-2026-12.tar.gz
SHA256=bb143e9cfcab34212fe431d40d8b728d75e6d1fd6491d7c0fa91cf97e07ec1fe
RELEASE_DIR="odin-macos-arm64-nightly+2026-12-01"
URL="https://github.com/odin-lang/Odin/releases/download/$TAG/$TARBALL"
mkdir -p "$ROOT/third_party"

# 1. Upstream source at the pinned commit.
SRC="$ROOT/third_party/odin"
if [ ! -d "$SRC/.git" ]; then
  git clone --quiet --depth 1 --branch "$TAG" "${ODIN_GIT_URL:-https://github.com/odin-lang/Odin.git}" "$SRC"
fi
got="$(git -C "$SRC" rev-parse HEAD)"
[ "$got" = "$COMMIT" ] || { echo "third_party/odin is at $got, expected $COMMIT" >&2; exit 1; }
[ -z "$(git -C "$SRC" status --porcelain)" ] || { echo "third_party/odin has local changes; Vili's results assume it is unmodified" >&2; exit 1; }
echo "upstream source: third_party/odin at $COMMIT (unmodified)"

# 2. Official release binary, verified by SHA-256.
REL="$ROOT/third_party/odin-release"
mkdir -p "$REL"
if [ ! -f "$REL/$TARBALL" ]; then
  if [ -n "${ODIN_RELEASE_TARBALL:-}" ]; then
    cp "$ODIN_RELEASE_TARBALL" "$REL/$TARBALL"
  else
    curl -fsSL -o "$REL/$TARBALL.part" "$URL"
    mv "$REL/$TARBALL.part" "$REL/$TARBALL"
  fi
fi
echo "$SHA256  $REL/$TARBALL" | shasum -a 256 -c --quiet - || { echo "checksum mismatch for $TARBALL" >&2; exit 1; }
if [ ! -x "$REL/$RELEASE_DIR/odin" ]; then
  tar -xzf "$REL/$TARBALL" -C "$REL"
fi
v="$("$REL/$RELEASE_DIR/odin" version)"
case "$v" in
  *dev-2026-12*709b1cf*) echo "official compiler: $v" ;;
  *) echo "unexpected official compiler version: $v" >&2; exit 1 ;;
esac
