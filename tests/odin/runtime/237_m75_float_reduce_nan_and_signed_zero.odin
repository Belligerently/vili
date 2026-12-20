// M7.5 final audit: float simd_reduce_min/simd_reduce_max follow upstream's
// llvm.vector.reduce.fmin/fmax (fminnmv/fmaxnmv on arm64): NaN lanes are skipped (NaN only
// if every lane is NaN), and -0.0 orders below +0.0. Vili kept a NaN in lane 0 and ignored
// the sign of zero. Also fused_mul_add on little-endian floats (f32le, f64le).
package main

import "base:intrinsics"
import "core:fmt"

bits32 :: proc(x: f32) -> u32 { return transmute(u32)x }
bits64 :: proc(x: f64) -> u64 { return transmute(u64)x }

main :: proc() {
	nan := transmute(f32)u32(0x7fc00000)
	dn := transmute(f64)u64(0x7ff8000000000000)
	vs := [?]#simd[4]f32{
		{nan, 1, 2, 5},
		{3, nan, 2, 5},
		{3, 1, nan, 5},
		{3, 1, 2, nan},
		{nan, nan, nan, nan},
		{nan, nan, -7, nan},
		{0, -0.0, 0, 0},
		{-0.0, 0, -0.0, -0.0},
		{-0.0, -0.0, -0.0, -0.0},
		{1, -1, 0.5, -0.5},
	}
	for v in vs {
		fmt.println(bits32(intrinsics.simd_reduce_min(v)), bits32(intrinsics.simd_reduce_max(v)))
	}
	ws := [?]#simd[2]f64{{dn, 4}, {4, dn}, {dn, dn}, {0, -0.0}, {-0.0, 0}, {-3, 3}}
	for w in ws {
		fmt.println(bits64(intrinsics.simd_reduce_min(w)), bits64(intrinsics.simd_reduce_max(w)))
	}
	e8 := #simd[8]f32{2, nan, -0.0, 9, 0, nan, -4, 8}
	fmt.println(bits32(intrinsics.simd_reduce_min(e8)), bits32(intrinsics.simd_reduce_max(e8)))

	l: f32le = 2
	m: f64le = 1.5
	n: f64le = -1.5
	fmt.println(intrinsics.fused_mul_add(l, l, l), intrinsics.fused_mul_add(m, m, n))
}
