#!/bin/bash
# M7: the unit tests of markdown-preview's Markdown core (third_party/corpus/markdown-preview,
# pinned, unmodified), built as its own markdown-core/test.sh builds them, with a given
# compiler. The md4c parser is compiled into a static library in a temporary directory;
# pkg/ratex/lib/libmdcore_math.a is the prebuilt library the repository commits. $WORK must
# not contain spaces (mktemp's directory does not).
#
#   run_tests.sh COMPILER OUT_DIR [PACKAGE...]
#
# COMPILER is `odin` or `vili` (a path); each package's `test` output goes to
# OUT_DIR/<package>.txt and its exit status to OUT_DIR/<package>.status.
set -u
COMPILER="${1:?usage: run_tests.sh COMPILER OUT_DIR [PACKAGE...]}"
OUT="${2:?usage: run_tests.sh COMPILER OUT_DIR [PACKAGE...]}"
shift 2
PACKAGES=("$@")
[ ${#PACKAGES[@]} -eq 0 ] && PACKAGES=(document text layout history svg formula)
ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"
SRC="$ROOT/third_party/corpus/markdown-preview/markdown-core"
mkdir -p "$OUT"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

for file in md4c entity; do
	xcrun -sdk macosx clang -c -O2 \
		-Dmd_parse=mdcore_md_parse -Dentity_lookup=mdcore_entity_lookup \
		-Dmd_footnote_label_hash=mdcore_md_footnote_label_hash \
		-Dmd_footnote_label_same=mdcore_md_footnote_label_same \
		"$SRC/pkg/md4c/$file.c" -o "$WORK/$file.o" || exit 1
done
libtool -static -o "$WORK/libmdcore_md4c.a" "$WORK/md4c.o" "$WORK/entity.o" || exit 1
# Both compilers split -extra-linker-flags at spaces, so a library directory under a path
# with a space ("Odin Compiler") cannot be named there: the library is copied instead.
cp "$SRC/pkg/ratex/lib/libmdcore_math.a" "$WORK/" || exit 1

for package in "${PACKAGES[@]}"; do
	# As test.sh: with -debug (Vili accepts it and warns that it has no effect).
	"$COMPILER" test "$SRC/src/$package" -out:"$WORK/$package-tests" -debug \
		-extra-linker-flags:"-L$WORK" > "$OUT/$package.txt" 2>&1
	echo $? > "$OUT/$package.status"
done
