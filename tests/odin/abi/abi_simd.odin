// M7.5: #simd vectors across the Darwin arm64 C ABI, in both directions: 16- and 8-byte
// vectors in q and d registers, homogeneous short-vector aggregates of two to four members,
// a five-member aggregate and a 32-byte vector by address, an aggregate that no longer fits
// in v0..v7 on the stack, nine vector arguments, a 4-byte vector in a general register, a
// non-homogeneous aggregate, and callbacks from C into Odin "c" procedures.
package main

foreign import libc "system:System"
foreign import abi "abi_simd.o"

foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

f4 :: #simd[4]f32
d2 :: #simd[2]f64
i4 :: #simd[4]i32
b16 :: #simd[16]u8
f2 :: #simd[2]f32
b8 :: #simd[8]u8
b4 :: #simd[4]u8
f8 :: #simd[8]f32
F4x2 :: struct { a, b: f4 }
F4x4 :: struct { v: [4]f4 }
F4x5 :: struct { v: [5]f4 }
F2x3 :: struct { a, b, c: f2 }
Mixed :: struct { a: f4, b: f2 }

foreign abi {
	c_add_f4 :: proc "c" (a, b: f4) -> f4 ---
	c_mix :: proc "c" (k: i64, a: i4, d: f64, b: i4) -> i4 ---
	c_d2 :: proc "c" (a: d2) -> d2 ---
	c_b16 :: proc "c" (a, b: b16) -> b16 ---
	c_f2 :: proc "c" (a: f2, s: f32, b: f2) -> f2 ---
	c_b8 :: proc "c" (a: b8) -> b8 ---
	c_pair :: proc "c" (p: F4x2) -> F4x2 ---
	c_quad :: proc "c" (q: F4x4) -> F4x4 ---
	c_five :: proc "c" (q: F4x5) -> F4x5 ---
	c_f2x3 :: proc "c" (t: F2x3) -> F2x3 ---
	c_spill :: proc "c" (a0, a1, a2, a3, a4, a5, a6: f64, p: F4x2, after: f4) -> f4 ---
	c_nine :: proc "c" (a0, a1, a2, a3, a4, a5, a6, a7: f4, k: i64, a8: f4) -> f4 ---
	c_f8 :: proc "c" (a: f8) -> f8 ---
	c_b4 :: proc "c" (a: b4, k: i32) -> u32 ---
	c_mixed :: proc "c" (m: Mixed) -> Mixed ---
	c_drive :: proc "c" (cb: proc "c" (f4, f2, F4x2) -> f4, cb2: proc "c" (i64, F4x2) -> F4x2, cb3: proc "c" (d2) -> d2) ---
}

show4 :: proc "contextless" (tag: cstring, v: f4) {
	a := transmute([4]f32)v
	printf("O: %s %g %g %g %g\n", tag, f64(a[0]), f64(a[1]), f64(a[2]), f64(a[3]))
}
show2 :: proc "contextless" (tag: cstring, v: f2) {
	a := transmute([2]f32)v
	printf("O: %s %g %g\n", tag, f64(a[0]), f64(a[1]))
}

cb :: proc "c" (x: f4, y: f2, p: F4x2) -> f4 {
	show4("cb x", x)
	show2("cb y", y)
	show4("cb p.b", p.b)
	return x * p.a + p.b
}
cb2 :: proc "c" (k: i64, p: F4x2) -> F4x2 {
	printf("O: cb2 %lld\n", k)
	return {p.a + f4(f32(k)), p.b * 2}
}
cb3 :: proc "c" (z: d2) -> d2 {
	a := transmute([2]f64)z
	printf("O: cb3 %g %g\n", a[0], a[1])
	return z * z
}

main :: proc() {
	show4("add", c_add_f4({1, 2, 3, 4}, {0.5, 0.25, -1, 8}))
	r := transmute([4]i32)c_mix(3, {1, -2, 3, -4}, 2.5, {5, 6, 7, 8})
	printf("O: mix %d %d %d %d\n", r[0], r[1], r[2], r[3])
	dd := transmute([2]f64)c_d2({1.25, -3})
	printf("O: d2 %g %g\n", dd[0], dd[1])
	x := b16{1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 255}
	bb := transmute([16]u8)c_b16(x, x + 1)
	printf("O: b16 %u %u %u\n", u32(bb[0]), u32(bb[8]), u32(bb[15]))
	show2("f2", c_f2({1.5, 2}, 0.25, {4, -1}))
	b := transmute([8]u8)c_b8({1, 2, 3, 4, 5, 6, 7, 200})
	printf("O: b8 %u %u\n", u32(b[0]), u32(b[7]))
	p := c_pair({{1, 2, 3, 4}, {10, 20, 30, 40}})
	show4("pair a", p.a)
	show4("pair b", p.b)
	q := c_quad({{{1, 1, 1, 1}, {2, 2, 2, 2}, {3, 3, 3, 3}, {4, 4, 4, 4}}})
	for v in q.v {
		show4("quad", v)
	}
	five := c_five({{{1, 0, 0, 0}, {2, 0, 0, 0}, {3, 0, 0, 0}, {4, 0, 0, 0}, {5, 6, 7, 8}}})
	show4("five 0", five.v[0])
	t := c_f2x3({{1, 2}, {3, 4}, {5, 6}})
	show2("f2x3 a", t.a)
	show2("f2x3 c", t.c)
	show4("spill", c_spill(1, 2, 3, 4, 5, 6, 7, {{1, 2, 3, 4}, {9, 9, 9, 9}}, {100, 200, 300, 400}))
	v := f4{1, 1, 1, 1}
	show4("nine", c_nine(v, v * 2, v * 3, v * 4, v * 5, v * 6, v * 7, v * 8, 1000, v * 9))
	e := transmute([8]f32)c_f8({1, 2, 3, 4, 5, 6, 7, 8})
	printf("O: f8 %g %g\n", f64(e[0]), f64(e[7]))
	printf("O: b4 %u\n", c_b4({1, 2, 3, 250}, -3))
	m := c_mixed({{1, 2, 3, 4}, {5, 6}})
	show4("mixed a", m.a)
	show2("mixed b", m.b)
	c_drive(cb, cb2, cb3)
}
