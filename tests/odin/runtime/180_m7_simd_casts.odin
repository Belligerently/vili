// M7: non-constant scalar-to-array/#simd broadcasts and lane-wise #simd casts (upstream
// check_is_castable_to); out-of-range float lanes are left out (undefined upstream).
package main

import "core:fmt"
import "core:simd"
import "base:intrinsics"

Bytes :: #simd[16]u8
Lanes :: #simd[16]u32

splat :: proc(c: u8) -> simd.u8x16 { return simd.u8x16(c) }

main :: proc() {
	buf: [32]u8
	for i in 0..<32 { buf[i] = u8(i * 9) }
	sums: Lanes
	for i in 0..<2 {
		sums += cast(Lanes)intrinsics.unaligned_load((^Bytes)(&buf[i * 16]))
	}
	fmt.println(simd.to_array(sums))
	fmt.println(simd.to_array(splat(200)))
	f := 2.75
	v := (#simd[4]f32)(f)
	n := 7
	w := (#simd[4]i64)(n)
	fmt.println(v, w, cast(#simd[4]i32)v, cast(#simd[4]f64)w, cast(#simd[4]u8)#simd[4]i32{-1, 256, 3, 300})
	a := ([4]f32)(f)
	b := ([3]int)(n)
	fmt.println(a, b, ([2]f64)(n))
	neg := #simd[4]f32{-1.5, 2.5, 1e3, -0.0}
	fmt.println(cast(#simd[4]i32)neg, cast(#simd[4]u16)#simd[4]i8{-1, -128, 127, 0})
}
