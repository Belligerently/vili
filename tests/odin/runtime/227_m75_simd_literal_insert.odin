// M7.5: 16-byte #simd literals are built in a vector register (lane inserts): positional,
// indexed, ranged and partial literals; elements that are calls, ternaries and other
// vectors' lanes; every lane type with a NEON form.
package main

import "base:intrinsics"
import "core:fmt"

calls := 0

f :: proc(x: i32) -> i32 {
	calls += 1
	return x * 10 + i32(calls)
}

g :: proc(x: f32) -> f32 {
	calls += 1
	return x + 0.5
}

main :: proc() {
	k: i32 = 7
	b := true
	a := #simd[4]i32{f(1), b ? k : -k, f(2), 3}
	c := #simd[4]i32{2 = f(3), 0 = k}
	d := #simd[8]u16{0 ..= 3 = u16(k), 6 = 9}
	e := #simd[16]i8{1, -2, 3, -4, 5, -6, 7, -8, 9, -10, 11, -12, 13, -14, 15, i8(k)}
	h := #simd[2]f64{f64(g(1.5)), -0.0}
	m := #simd[4]f32{g(1), 2, b ? 3.25 : 4, intrinsics.simd_extract(#simd[4]f32{9, 8, 7, 6}, 1)}
	n := #simd[2]u64{max(u64), u64(k)}
	z := #simd[4]f32{}
	fmt.println(a, c, d)
	fmt.println(e, h, m, n, z, calls)
	fmt.println(a + c, intrinsics.simd_reduce_add_ordered(m), m * #simd[4]f32{1, 2, 3, 4})
	for i in 0 ..< 3 {
		v := #simd[4]i32{i32(i), i32(i) * 2, 0, f(i32(i))}
		fmt.println(v, v + #simd[4]i32{1, 1, 1, 1})
	}
}
