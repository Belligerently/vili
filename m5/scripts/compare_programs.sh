#!/bin/bash
# usage: compare_programs.sh DIR... ; compares official -o:none vs vili (native, cranelift)
ROOT="$(cd "$(dirname "$0")/../.." && pwd)"; O="$ROOT/third_party/odin-release/odin-macos-arm64-nightly+2026-12-01/odin"
V="${VILI:-$ROOT/target/release/vili}"
W="${W:-$(mktemp -d)}"
mkdir -p $W
for d in "$@"; do
  n=$(basename "$d")
  rm -rf $W/$n; mkdir -p $W/$n/o $W/$n/native $W/$n/cranelift
  if ! "$O" build "$d" -o:none -out:$W/$n/o.bin > $W/$n/o.build 2>&1; then echo "OFFICIAL-BUILD-FAIL $n: $(head -2 $W/$n/o.build)"; continue; fi
  (cd $W/$n/o && "$W/$n/o.bin" > ../o.out 2> ../o.err; echo $? > ../o.code)
  for b in native cranelift; do
    if ! "$V" build "$d" --runtime -o $W/$n/$b.bin --backend $b > $W/$n/$b.build 2>&1; then echo "VILI-BUILD-FAIL $n $b: $(head -3 $W/$n/$b.build)"; continue; fi
    (cd $W/$n/$b && "$W/$n/$b.bin" > ../$b.out 2> ../$b.err; echo $? > ../$b.code)
    if cmp -s $W/$n/o.out $W/$n/$b.out && cmp -s $W/$n/o.err $W/$n/$b.err && cmp -s $W/$n/o.code $W/$n/$b.code; then echo "SAME $n $b"; else echo "DIFF $n $b (code $(cat $W/$n/o.code) vs $(cat $W/$n/$b.code))"; diff $W/$n/o.out $W/$n/$b.out | head -6; diff $W/$n/o.err $W/$n/$b.err | head -4; fi
  done
done
