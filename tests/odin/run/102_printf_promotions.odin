// Tests C default argument promotions for c_varargs: i8/u8/i16/u16/bool -> int, f32 -> double, untyped constants.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

ret_i8 :: proc(x: i32) -> i8 { return i8(x) }
ret_u8 :: proc(x: i32) -> u8 { return u8(x) }
ret_f32 :: proc(x: f64) -> f32 { return f32(x) }

main :: proc() {
	a: i8 = -1
	b: u8 = 255
	c: i16 = -32768
	d: u16 = 65535
	e: bool = true
	f: bool = false
	printf("as %%d: %d %d %d %d %d %d\n", a, b, c, d, e, f)
	printf("as %%x: %x %x %x %x\n", a, b, c, d)
	printf("as %%u: %u %u\n", a, c)
	g: f32 = 0.1
	h: f32 = -3.5
	k: f32 = 16777217
	printf("f32: %.10f %f %f %e\n", g, h, k, g)
	// call results promote too
	printf("results: %d %u %f\n", ret_i8(200), ret_u8(-1), ret_f32(2.75))
	// expressions of small types
	printf("exprs: %d %d %u %d\n", a + a, -a, b + 1, c - 1)
	// untyped constants: integers become int (64-bit), floats become f64
	printf("untyped: %lld %lld %f %f %lld\n", 42, -1, 1.5, 1.0 / 3.0, 1 << 40)
	printf("rune/char: %d %c %d\n", 'A', 'B', '\n')
	printf("bool consts: %d %d\n", true, false)
	// typed i32/u32 not promoted further
	p: i32 = -2
	q: u32 = 0xFFFF_FFFE
	printf("i32/u32: %d %u %x\n", p, q, q)
	// mixing promoted and 64-bit args in the same call
	r: i64 = -3
	printf("mix: %d %lld %d %f %d %lld %f\n", a, r, b, h, e, r * r, g)
}
