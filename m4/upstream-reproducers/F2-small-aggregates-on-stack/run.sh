#!/bin/sh
# Build and run with the official compiler. ODIN defaults to `odin` on PATH.
set -eu
cd "$(dirname "$0")"
ODIN=${ODIN:-odin}
mkdir -p out/ir
clang -O2 -c -arch arm64 repro_c.c -o repro_c.o
"$ODIN" build repro.odin -file -o:none -out:out/repro
./out/repro
# How each side declares `take` (official: i8/i32 for the aggregates; clang: i64):
"$ODIN" build repro.odin -file -o:none -build-mode:llvm-ir -out:out/ir >/dev/null
grep -h "declare .*@take" out/ir/*.ll
clang -O1 -S -emit-llvm -arch arm64 repro_c.c -o - | grep "^define .*@take"
