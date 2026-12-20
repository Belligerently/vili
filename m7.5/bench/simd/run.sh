#!/bin/bash
# M7.5 SIMD benchmark: builds simd_kernels.{odin,c} with Vili, official Odin (-o:none,
# -o:speed) and Apple Clang (-O0, -O2), checks that every build prints the same checksum,
# and times each kernel with hyperfine (median of 10 runs after 2 warm-ups).
# Usage: run.sh OUT_DIR   (run from the repository root; needs hyperfine)
set -euo pipefail
R=$(pwd)
D=$R/m7.5/bench/simd
OUT=${1:?output directory}
B=$(mktemp -d)
O=$R/third_party/odin-release/odin-macos-arm64-nightly+2026-12-01/odin
V=$R/target/release/vili
export ODIN_ROOT=$R/third_party/odin
mkdir -p "$OUT"
for k in 0 1 2 3 4 5; do
	clang -O0 -DKERNEL=$k "$D/simd_kernels.c" -o "$B/c_O0_$k"
	clang -O2 -DKERNEL=$k "$D/simd_kernels.c" -o "$B/c_O2_$k"
	"$O" build "$D/simd_kernels.odin" -file -o:none -define:KERNEL=$k -out:"$B/odin_none_$k"
	"$O" build "$D/simd_kernels.odin" -file -o:speed -define:KERNEL=$k -out:"$B/odin_speed_$k"
	"$V" build "$D/simd_kernels.odin" -define:KERNEL=$k -o "$B/vili_$k"
	ref=$("$B/odin_none_$k")
	for b in c_O0 c_O2 odin_speed vili; do
		got=$("$B/${b}_$k")
		if [ "$got" != "$ref" ]; then echo "kernel $k: $b printed '$got', official -o:none '$ref'" >&2; exit 1; fi
	done
	echo "kernel $k: all builds print: $ref"
	hyperfine -N -w 2 -r 10 --export-json "$OUT/kernel$k.json" \
		-n vili "$B/vili_$k" -n odin_none "$B/odin_none_$k" -n odin_speed "$B/odin_speed_$k" \
		-n clang_O0 "$B/c_O0_$k" -n clang_O2 "$B/c_O2_$k" >/dev/null
done
rm -rf "$B"
python3 - "$OUT" <<'PY'
import json, sys, os
out = sys.argv[1]
names = {0: "all", 1: "saxpy (f32x4 mul+add)", 2: "dot (f32x4, reduce_add_ordered)", 3: "clamp+select (i32x4 min/max/gt/select)", 4: "saturating_add (u16x8)", 5: "shr by vector + reduce_xor (i32x4)"}
rows = []
for k in range(6):
    d = json.load(open(os.path.join(out, f"kernel{k}.json")))
    med = {r["name"]: r["summary"]["time_wall_clock"]["median"] * 1000 for r in d["results"]}
    for r in d["results"]:
        r["command"] = r["name"]  # the build directory is temporary
    json.dump(d, open(os.path.join(out, f"kernel{k}.json"), "w"), indent=1)
    rows.append((k, med))
cols = ["vili", "odin_none", "odin_speed", "clang_O0", "clang_O2"]
with open(os.path.join(out, "summary.md"), "w") as f:
    f.write("| kernel | " + " | ".join(c + " ms" for c in cols) + " | vili / odin_none |\n|---|" + "---|" * (len(cols) + 1) + "\n")
    for k, m in rows:
        f.write(f"| {names[k]} | " + " | ".join(f"{m[c]:.1f}" for c in cols) + f" | {m['vili'] / m['odin_none']:.2f} |\n")
print(open(os.path.join(out, "summary.md")).read())
PY
