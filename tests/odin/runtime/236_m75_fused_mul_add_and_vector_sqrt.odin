// M7.5: intrinsics.fused_mul_add on f32, f64 and #simd vectors of them (one rounding, as
// upstream's llvm.fma), and sqrt of #simd vectors; both reached by core:simd. The inputs
// are chosen so that a separately rounded `a * b + c` gives a different result.
package main

import "base:intrinsics"
import "core:fmt"

main :: proc() {
	a := f64(1) + 1.0 / 1073741824
	b := f64(1) - 1.0 / 1073741824
	c := f64(-1)
	fused := intrinsics.fused_mul_add(a, b, c)
	plain := a * b + c
	fmt.println(fused, plain, fused == plain)

	x := f32(1) + 1.0 / 8192
	y := f32(1) - 1.0 / 8192
	fmt.println(intrinsics.fused_mul_add(x, y, -1), x * y - 1)
	fmt.println(intrinsics.fused_mul_add(f32(2), 3, 4), intrinsics.fused_mul_add(1.5, f64(2), 0.25))

	va := #simd[4]f32{x, 2, -3, 0.5}
	vb := #simd[4]f32{y, 4, 5, 0.25}
	vc := #simd[4]f32{-1, 1, -1, 1}
	fmt.println(intrinsics.fused_mul_add(va, vb, vc))
	da := #simd[2]f64{a, 3}
	fmt.println(intrinsics.fused_mul_add(da, #simd[2]f64{b, 3}, #simd[2]f64{c, -9}))
	fmt.println(intrinsics.sqrt(#simd[4]f32{4, 2, 0, 1e10}), intrinsics.sqrt(#simd[2]f64{2, 81}))
	nan := transmute([2]f64)intrinsics.sqrt(#simd[2]f64{-1, 0})
	fmt.println(nan[0] != nan[0], nan[1])
	big := intrinsics.fused_mul_add(#simd[8]f32{1, 2, 3, 4, 5, 6, 7, 8}, 2, #simd[8]f32{1, 1, 1, 1, 1, 1, 1, 1})
	fmt.println(big)
}
