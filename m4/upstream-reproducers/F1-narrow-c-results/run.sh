#!/bin/sh
# Build and run with the official compiler. ODIN defaults to `odin` on PATH.
set -eu
cd "$(dirname "$0")"
ODIN=${ODIN:-odin}
mkdir -p out
clang -O2 -c -arch arm64 repro_c.c -o repro_c.o
"$ODIN" build repro.odin -file -o:none -out:out/repro
./out/repro
# The LLVM IR of the Odin side (no `zeroext`/`signext` on the results, no truncation):
mkdir -p out/ir && "$ODIN" build repro.odin -file -o:none -build-mode:llvm-ir -out:out/ir >/dev/null
grep -hE "define .*@(add_u8|add_u16|neg_i8)\\b" out/ir/*.ll
