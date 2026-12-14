// Tests caller-side sign/zero extension of narrow integer args (Apple arm64 rule) and special float values across the C ABI.
package main

foreign import libc "system:System"
foreign import abi "abi_extension.o"

foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

foreign abi {
	c_seen_i8 :: proc "c" (x: i8) -> i32 ---
	c_seen_u8 :: proc "c" (x: u8) -> i32 ---
	c_seen_i16 :: proc "c" (x: i16) -> i32 ---
	c_seen_u16 :: proc "c" (x: u16) -> i32 ---
	c_seen_bool :: proc "c" (x: bool) -> i32 ---
	c_seen_many :: proc "c" (a: i8, b: u8, c: i16, d: u16, e: i8, f: u8, g: i16, h: u16, i: i8) -> i32 ---
	c_describe_f64 :: proc "c" (x: f64) -> f64 ---
	c_describe_f32 :: proc "c" (x: f32) -> f32 ---
	c_make_inf :: proc "c" (sign: i32) -> f64 ---
	c_make_nan :: proc "c" () -> f64 ---
	c_make_negzero :: proc "c" () -> f64 ---
	c_make_f32_subnormal :: proc "c" () -> f32 ---
}

main :: proc() {
	// values whose wider registers hold other bits before narrowing
	w: i32 = 0x1234_5680
	v: i64 = -0x7FFF_FFFF_FFFF_0001
	printf("O got %d\n", c_seen_i8(i8(w)))
	printf("O got %d\n", c_seen_u8(u8(w)))
	printf("O got %d\n", c_seen_i16(i16(v)))
	printf("O got %d\n", c_seen_u16(u16(v)))
	printf("O got %d\n", c_seen_i8(-1))
	printf("O got %d\n", c_seen_u8(255))
	printf("O got %d\n", c_seen_i16(-32768))
	printf("O got %d\n", c_seen_u16(65535))
	b := w > 0
	printf("O got %d\n", c_seen_bool(b))
	printf("O got %d\n", c_seen_bool(!b))
	// arithmetic results that wrap at the narrow width
	x: i8 = 127
	x += 1
	y: u16 = 0
	y -= 1
	printf("O got %d\n", c_seen_i8(x))
	printf("O got %d\n", c_seen_u16(y))
	printf("O many -> %d\n", c_seen_many(i8(w), u8(w), i16(v), u16(v), -128, 128, -1, 1, -2))

	// special float values: created in Odin by runtime division, and created in C
	z: f64 = 0
	inf := 1 / z
	nan := z / z
	nz := -z
	r := c_describe_f64(inf)
	printf("O back: %f\n", r)
	r = c_describe_f64(-inf)
	printf("O back: %f\n", r)
	r = c_describe_f64(nan)
	printf("O back is nan: %d\n", r != r)
	r = c_describe_f64(nz)
	printf("O back: %f (1/back=%f)\n", r, 1 / r)
	r = c_describe_f64(4.9e-324)
	printf("O back: %e\n", r)
	z32: f32 = 0
	f := c_describe_f32(1 / z32)
	printf("O back f32: %f\n", f)
	f = c_describe_f32(-z32)
	printf("O back f32: %f\n", f)
	f = c_describe_f32(1.5e-45)
	printf("O back f32: %e\n", f)
	ci := c_make_inf(-1)
	cn := c_make_nan()
	cz := c_make_negzero()
	cs := c_make_f32_subnormal()
	printf("O from C: inf=%f nan!=nan %d negzero=%f 1/negzero=%f sub=%e sub>0 %d\n", ci, cn != cn, cz, 1 / cz, cs, cs > 0)
	printf("O from C to ints (observed -o:none): %lld %lld %d\n", i64(ci), i64(cn), i32(cz))
}
