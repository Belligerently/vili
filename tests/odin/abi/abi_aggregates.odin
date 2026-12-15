// M3B: the C ABI for aggregates (structs of every AAPCS64 class: 1..40 bytes, HFAs, mixed,
// odd sizes, 16-byte alignment, register exhaustion), in both directions.
package main

foreign import libc "system:System"
foreign import abi "abi_aggregates.o"

foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

S1 :: struct { a: u8 }
S3 :: struct { a, b, c: u8 }
S8 :: struct { a, b: i32 }
S12 :: struct { a, b, c: i32 }
S16 :: struct { a, b: i64 }
S24 :: struct { a: i64, b: f64, c: i64 }
S40 :: struct { v: [5]i64 }
H2 :: struct { x, y: f32 }
H3 :: struct { x, y, z: f32 }
H4 :: struct { a, b, c, d: f64 }
Mixed :: struct { a: u8, b: f32 }
Odd :: struct { s: i16, arr: [5]u8 }
A16 :: struct #align(16) { a, b: i64 }

foreign abi {
	c_s1 :: proc "c" (x: S1) -> S1 ---
	c_s3 :: proc "c" (x: S3) -> S3 ---
	c_s8 :: proc "c" (x: S8) -> S8 ---
	c_s12 :: proc "c" (x: S12) -> S12 ---
	c_s16 :: proc "c" (x: S16) -> S16 ---
	c_s24 :: proc "c" (x: S24) -> S24 ---
	c_s40 :: proc "c" (x: S40) -> S40 ---
	c_h2 :: proc "c" (x: H2) -> H2 ---
	c_h3 :: proc "c" (x: H3) -> H3 ---
	c_h4 :: proc "c" (x: H4) -> H4 ---
	c_mixed :: proc "c" (x: Mixed) -> Mixed ---
	c_odd :: proc "c" (x: Odd) -> Odd ---
	c_a16 :: proc "c" (pad: i32, x: A16) -> A16 ---
	c_a16_stack :: proc "c" (a, b, c, d, e, f, g, h: i64, p: i32, x: A16, q: i32) -> i64 ---
	c_exhaust :: proc "c" (a, b, c, d, e, f, g: i64, s: S16, h: i64) -> i64 ---
	c_hfa_exhaust :: proc "c" (a: H4, b: H3, c: H2, d: f64) -> f64 ---
	c_modify :: proc "c" (x: S40) -> i64 ---
	c_drive :: proc "c" () ---
}

@(export)
odin_s12 :: proc "c" (x: S12) -> S12 { return {x.c * 10, x.b * 10, x.a * 10} }
@(export)
odin_h3 :: proc "c" (x: H3, k: f32) -> H3 { return {x.x * k, x.y * k, x.z * k} }
@(export)
odin_s40 :: proc "c" (base: i64) -> (r: S40) {
	for i in 0..<5 { r.v[i] = base + i64(i) }
	return
}
@(export)
odin_mixed :: proc "c" (a, b: Mixed) -> Mixed { return {a.a + b.a, a.b + b.b} }
@(export)
odin_many :: proc "c" (a, b, c, d: S16, e: S8) -> i64 { return a.a + b.b + c.a + d.b + i64(e.a) * 100 + i64(e.b) * 1000 }

main :: proc() {
	s1 := c_s1({41})
	s3 := c_s3({1, 2, 3})
	s8 := c_s8({-5, 6})
	s12 := c_s12({1, 10, 100})
	printf("%d | %d %d %d | %d %d | %d %d %d\n", s1.a, s3.a, s3.b, s3.c, s8.a, s8.b, s12.a, s12.b, s12.c)
	s16 := c_s16({1 << 40, -3})
	s24 := c_s24({7, 1.25, -9})
	s40 := c_s40({{1, 2, 3, 4, 5}})
	printf("%lld %lld | %lld %.2f %lld | %lld %lld\n", s16.a, s16.b, s24.a, s24.b, s24.c, s40.v[0], s40.v[4])
	h2 := c_h2({1, 2})
	h3 := c_h3({1, 2, 3})
	h4 := c_h4({1, 2, 3, 4})
	m := c_mixed({100, 1.5})
	printf("%.1f %.1f | %.1f %.1f | %.1f %.1f | %d %.1f\n", h2.x, h2.y, h3.x, h3.z, h4.a, h4.d, m.a, m.b)
	o := c_odd({300, {1, 2, 3, 4, 5}})
	printf("%d %d %d\n", o.s, o.arr[1], o.arr[4])
	a := c_a16(3, {10, 20})
	printf("%lld %lld\n", a.a, a.b)
	printf("%lld\n", c_a16_stack(1, 2, 3, 4, 5, 6, 7, 8, 9, {3, 4}, 5))
	printf("%lld\n", c_exhaust(1, 2, 3, 4, 5, 6, 7, {8, 9}, 10))
	printf("%.2f\n", c_hfa_exhaust({1, 2, 3, 4}, {5, 6, 7}, {8, 9}, 10))
	big := S40{{1, 2, 3, 4, 5}}
	printf("%lld %lld\n", c_modify(big), big.v[0])
	c_drive()
}
