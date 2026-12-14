// Tests the C ABI with more than 8 integer args, more than 8 float args, packed small stack args, interleaving, and C variadics.
package main

foreign import libc "system:System"
foreign import abi "abi_many_args.o"

foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

foreign abi {
	c_ints12 :: proc "c" (a, b, c, d, e, f, g, h, i, j, k, l: i64) -> i64 ---
	c_doubles10 :: proc "c" (a, b, c, d, e, f, g, h, i, j: f64) -> f64 ---
	c_floats11 :: proc "c" (a, b, c, d, e, f, g, h, i, j, k: f32) -> f32 ---
	c_small10 :: proc "c" (a: i8, b: u8, c: i16, d: u16, e: i8, f: u8, g: i16, h: u16, i: i8, j: i16) -> i32 ---
	c_stack_mix :: proc "c" (r0, r1, r2, r3, r4, r5, r6, r7: i64, s0: i8, s1: i16, s2: i32, s3: i8, s4: i64, s5: u8, s6: bool, s7: u16) -> i64 ---
	c_interleaved :: proc "c" (i0: i32, d0: f64, i1: i64, f1: f32, i2: u8, d2: f64, i3: i16, f3: f32,
	                           i4: u32, d4: f64, i5: i8, f5: f32, i6: u64, d6: f64, i7: bool, f7: f32,
	                           i8v: i32, d8: f64, i9: u16, f9: f32) -> f64 ---
	c_sum_varargs :: proc "c" (count: i32, #c_vararg args: ..any) -> i64 ---
	c_mixed_varargs :: proc "c" (count: i32, #c_vararg args: ..any) -> f64 ---
}

main :: proc() {
	r := c_ints12(1, -2, 3, -4, 5, -6, 7, -8, 9, -10, 11, -12)
	printf("O ints12 -> %lld\n", r)
	x: i64 = 1 << 40
	r = c_ints12(x, x + 1, x + 2, x + 3, x + 4, x + 5, x + 6, x + 7, -x, -x - 1, 9223372036854775807, -9223372036854775807)
	printf("O ints12 big -> %lld\n", r)
	d := c_doubles10(0.5, 1.5, 2.5, 3.5, 4.5, 5.5, 6.5, 7.5, 8.5, 1e100)
	printf("O doubles10 -> %g\n", d)
	f := c_floats11(1, 2, 3, 4, 5, 6, 7, 8, 9.5, 10.25, -0.125)
	printf("O floats11 -> %f\n", f)
	s := c_small10(-1, 255, -32768, 65535, -128, 128, 32767, 1, 127, -2)
	printf("O small10 -> %d\n", s)
	m1: i8 = -1
	s = c_small10(m1, u8(m1), i16(m1), u16(i16(m1)), m1, u8(m1), i16(m1), u16(i16(m1)), m1, i16(m1))
	printf("O small10 neg -> %d\n", s)
	sm := c_stack_mix(10, 11, 12, 13, 14, 15, 16, 17, -5, -300, -70000, 100, -1, 250, true, 65000)
	printf("O stack_mix -> %lld\n", sm)
	iv := c_interleaved(-1, 0.5, -10000000000, 1.25, 200, 2.5, -300, 3.75,
		4000000000, 4.5, -100, 5.25, 18446744073709551615, 6.5, true, 7.75,
		2147483647, 8.5, 65535, 9.25)
	printf("O interleaved -> %f\n", iv)
	// C variadic callee: Odin passes 64-bit ints for untyped constants and typed i64 values
	v := c_sum_varargs(5, i64(1), i64(-2), i64(3), i64(1) << 40, i64(-9223372036854775807))
	printf("O sum_varargs -> %lld\n", v)
	v = c_sum_varargs(10, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10)
	printf("O sum_varargs 10 -> %lld\n", v)
	// small ints promote to int, f32 promotes to double
	a: i8 = -7
	b: u16 = 65535
	c: f32 = 0.25
	mv := c_mixed_varargs(4, a, 1.5, b, c, true, 2.0, i32(-3), f64(-0.5))
	printf("O mixed_varargs -> %f\n", mv)
}
