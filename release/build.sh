#!/bin/bash
# Build and stage a Vili release candidate locally. Publishes nothing.
#
# usage: release/build.sh [OUT_DIR]      (default: work/release)
#
# 1. Builds the native-only compiler (`--no-default-features --features native`: no
#    Cranelift, no LLVM) twice, in two separate target directories, with `--cfg
#    vili_release` (no development fallback paths) and `--remap-path-prefix` (no path of
#    this machine in panic locations), and checks that the two executables are identical.
# 2. Stages PREFIX/{LICENSE, NOTICE, bin/vili, lib/vili/odin/{base,core,LICENSE},
#    share/doc/vili/...}: Vili under Apache-2.0 (LICENSE, NOTICE); upstream Odin
#    dev-2026-12 `base` and `core`, unmodified, under their own licences;
#    `vendor` is left out (its bindings and binaries carry many other licences).
# 3. Writes a deterministic tarball (sorted entries, fixed owner and times, `gzip -n`) and
#    SHA256SUMS, and refuses to finish if the staged tree contains a private path or name.
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
OUT="${1:-$ROOT/work/release}"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -1)"
NAME="vili-$VERSION-arm64-macos"
ODIN_SRC="$ROOT/third_party/odin"
ODIN_COMMIT="709b1cf510c95f4890976aae2f57e06e2efde230"
# Fixed timestamp for the archive: 2026-12-01 00:00:00 UTC (the Odin dev-2026-12 baseline).
EPOCH=1796083200

[ "$(git -C "$ODIN_SRC" rev-parse HEAD)" = "$ODIN_COMMIT" ] || { echo "third_party/odin is not at $ODIN_COMMIT" >&2; exit 1; }
[ -z "$(git -C "$ODIN_SRC" status --porcelain)" ] || { echo "third_party/odin has local changes" >&2; exit 1; }

REV="$(git -C "$ROOT" rev-parse --short=12 HEAD)"
# What the release binary is built from: the sources and manifests of the crates
# (not their tests), and the workspace manifest and lock file.
INPUTS=(Cargo.toml Cargo.lock ':(glob)crates/*/Cargo.toml' ':(glob)crates/*/build.rs' ':(glob)crates/*/src/**')
if [ -n "$(git -C "$ROOT" status --porcelain -- "${INPUTS[@]}")" ]; then
  # A candidate built from uncommitted sources says so, with a hash of what was built.
  DIFF_HASH="$(cd "$ROOT" && { git diff HEAD -- "${INPUTS[@]}"; git ls-files --others --exclude-standard -- "${INPUTS[@]}" | sort | tr '\n' '\0' | xargs -0 cat 2>/dev/null; } | shasum -a 256 | cut -c1-12)"
  REV="$REV+uncommitted-$DIFF_HASH"
fi

# Compiler flags, one per element: CARGO_ENCODED_RUSTFLAGS separates them with 0x1f, as
# the repository path may contain spaces (RUSTFLAGS would split it).
FLAGS=(--cfg vili_release "--remap-path-prefix=$ROOT=vili" "--remap-path-prefix=$HOME/.cargo=cargo" "--remap-path-prefix=$HOME/.rustup=rustup")
ENCODED="$(IFS=$'\x1f'; printf '%s' "${FLAGS[*]}")"
build() { # $1 = target directory
  # Debug symbols stripped: Apple ld's debug map names every object file by absolute path
  # (this machine's path, and the target directory, which made the two builds differ).
  env -u RUSTFLAGS VILI_GIT_REV="$REV" SOURCE_DATE_EPOCH="$EPOCH" CARGO_ENCODED_RUSTFLAGS="$ENCODED" CARGO_PROFILE_RELEASE_STRIP=debuginfo \
    cargo build --release --locked -p vili --no-default-features --features native --target-dir "$1" --quiet
}
# OUT is emptied first, so only a new or empty directory, or one this script wrote (it
# holds SHA256SUMS and stage/ and nothing it did not write), is accepted (M5.5 final audit:
# `release/build.sh ~` would have deleted the home directory).
if [ -e "$OUT" ] && [ -n "$(ls -A "$OUT")" ]; then
  [ -d "$OUT" ] && [ -f "$OUT/SHA256SUMS" ] && [ -d "$OUT/stage" ] \
    && [ -z "$(ls -A "$OUT" | grep -vxE 'SHA256SUMS|files\.txt|stage|vili-.*-arm64-macos\.tar\.gz')" ] \
    || { echo "release/build.sh: $OUT is not empty and is not an earlier release output; refusing to delete it" >&2; exit 1; }
fi
rm -rf "$OUT" && mkdir -p "$OUT" && OUT="$(cd "$OUT" && pwd)"
echo "== building $NAME ($REV), twice"
build "$ROOT/target/release-a"
build "$ROOT/target/release-b"
A="$ROOT/target/release-a/release/vili"; B="$ROOT/target/release-b/release/vili"
if cmp -s "$A" "$B"; then echo "   reproducible: the two builds are identical ($(shasum -a 256 "$A" | cut -c1-16)...)"
else echo "   NOT reproducible: the two builds differ" >&2; exit 1; fi
"$A" --backends | grep -qx native && ! "$A" --backends | grep -q cranelift || { echo "not a native-only build" >&2; exit 1; }

STAGE="$OUT/stage/$NAME"
mkdir -p "$STAGE/bin" "$STAGE/lib/vili/odin" "$STAGE/share/doc/vili"
cp "$A" "$STAGE/bin/vili"
# Upstream libraries, unmodified (git archive: tracked files only, no build output).
git -C "$ODIN_SRC" archive --format=tar "$ODIN_COMMIT" base core LICENSE | tar -x -C "$STAGE/lib/vili/odin"
cat > "$STAGE/lib/vili/odin/PROVENANCE.txt" <<EOF
These are the base and core library collections of the Odin programming language,
https://github.com/odin-lang/Odin, tag dev-2026-12, commit $ODIN_COMMIT,
unmodified. They are not part of Vili and are distributed under their own licences:
LICENSE (zlib) and the licence files inside base/ and core/ (for example
base/runtime/LICENSE-compiler-rt.txt, core/mem/tlsf/LICENSE). The vendor collection is
not included; to use vendor: imports, set ODIN_ROOT to a full Odin dev-2026-12 tree.
EOF
for f in README.md CHANGELOG.md CONTRIBUTING.md SECURITY.md; do cp "$ROOT/$f" "$STAGE/share/doc/vili/"; done
# In the repository these link to `../../SECURITY.md` and `../../CONTRIBUTING.md`; staged,
# they sit next to those files.
for f in RELEASE-NOTES.md COMPATIBILITY.md KNOWN-LIMITATIONS.md INSTALL.md; do
  sed -e 's#](\.\./\.\./SECURITY\.md)#](SECURITY.md)#g' -e 's#](\.\./\.\./CONTRIBUTING\.md)#](CONTRIBUTING.md)#g' \
    "$ROOT/docs/release/$f" > "$STAGE/share/doc/vili/$f"
done
# Vili's own licence (Apache-2.0) and NOTICE, at the top of the archive.
cp "$ROOT/LICENSE" "$STAGE/LICENSE"
cp "$ROOT/NOTICE" "$STAGE/NOTICE"
"$ROOT/release/notices.sh" > "$STAGE/share/doc/vili/THIRD-PARTY-NOTICES.txt"
cp "$ROOT/docs/release/INSTALL.md" "$STAGE/INSTALL.md"

# Nothing private or local may be distributed.
echo "== scanning the staged tree"
# Documents: home directories, temporary directories, this user's name, assistant state.
# (They may name the repository's `third_party/` directory: README's build instructions.)
# On a CI machine the account is a generic one (`runner` on GitHub, a word the documents
# use), so its name is not looked for there; the path checks still apply.
PRIVATE_RE="/Users/|/private/|/home/|\.claude"
if [ "${CI:-}" != "true" ]; then PRIVATE_RE="$PRIVATE_RE|$(id -un)"; fi
# The executable must not name the development tree either.
BIN_RE="$PRIVATE_RE|third_party|odin-release|target/release"
if grep -rIlE "$PRIVATE_RE" "$STAGE" --exclude-dir=odin | grep -v '^$'; then echo "private strings found (above)" >&2; exit 1; fi
if strings -a "$STAGE/bin/vili" | grep -E "$BIN_RE"; then echo "private strings in the executable (above)" >&2; exit 1; fi
echo "   no private paths or names"

# Deterministic archive.
find "$OUT/stage" -exec touch -h -t 202612010000.00 {} +
(cd "$OUT/stage" && find "$NAME" -print | LC_ALL=C sort > "$OUT/files.txt" \
  && tar --uid 0 --gid 0 --uname root --gname wheel --no-recursion -n -cf - -T "$OUT/files.txt" | gzip -n -9 > "$OUT/$NAME.tar.gz")
(cd "$OUT" && shasum -a 256 "$NAME.tar.gz" > SHA256SUMS && shasum -a 256 "stage/$NAME/bin/vili" | sed "s|stage/||" >> SHA256SUMS)
echo "== $OUT/$NAME.tar.gz ($(du -h "$OUT/$NAME.tar.gz" | cut -f1)), $(wc -l < "$OUT/files.txt" | tr -d ' ') entries"
cat "$OUT/SHA256SUMS"
