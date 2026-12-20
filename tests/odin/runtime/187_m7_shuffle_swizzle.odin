// M7: intrinsics.simd_shuffle and the swizzle builtin on arrays and #simd vectors (constant lane
// permutations; operands evaluated once, left to right).
package main

import "core:fmt"
import "core:simd"
import "base:intrinsics"

V3 :: [3]f32
S :: struct { a: u8, b: i64 }

rot :: proc(x: #simd[4]u32) -> #simd[4]u32 { return intrinsics.simd_shuffle(x, x, 1, 2, 3, 0) }

main :: proc() {
	a := #simd[4]u32{1, 2, 3, 4}
	b := #simd[4]u32{10, 20, 30, 40}
	fmt.println(intrinsics.simd_shuffle(a, b, 0, 4, 1, 5), intrinsics.simd_shuffle(a, b, 7, 7), rot(a))
	fmt.println(intrinsics.simd_shuffle(a, b, 0, 1, 2, 3, 4, 5, 6, 7), swizzle(a, 3, 2, 1, 0), swizzle(a, 0, 0))
	v := V3{1, 2, 3}
	w: V3 = swizzle(v, 2, 1, 0)
	x := swizzle(v, 0, 0, 1, 1)
	y: [2]f32 = swizzle(v, 1, 2)
	fmt.println(w, x, y, type_of(swizzle(v, 2, 1, 0)) == V3, size_of(x))
	ss := [3]S{{1, -1}, {2, -2}, {3, -3}}
	fmt.println(swizzle(ss, 2, 0), simd.swizzle(b, 1, 1, 0, 0))
	f := #simd[2]f64{1.5, -2.5}
	fmt.println(swizzle(f, 1, 0), intrinsics.simd_shuffle(f, f, 3, 0))
	n := 0
	get :: proc(n: ^int) -> #simd[4]u32 { n^ += 1; return {u32(n^), 0, 0, 0} }
	fmt.println(intrinsics.simd_shuffle(get(&n), get(&n), 4, 0), n)
}
