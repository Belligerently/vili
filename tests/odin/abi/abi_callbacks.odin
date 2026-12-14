// Tests C calling back into Odin @(export) proc "c" procedures with many/mixed/small args and small-int results.
package main

foreign import libc "system:System"
foreign import abi "abi_callbacks.o"

foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

foreign abi {
	c_drive :: proc "c" (round: i32) -> i64 ---
	c_countdown :: proc "c" (n: i32) -> i32 ---
}

@(export)
odin_sum10 :: proc "c" (a, b, c, d, e, f, g, h, i, j: i64) -> i64 {
	printf("O sum10 got %lld %lld %lld %lld %lld %lld %lld %lld %lld %lld\n", a, b, c, d, e, f, g, h, i, j)
	return a + b * 2 + c * 3 + d * 4 + e * 5 + f * 6 + g * 7 + h * 8 + i * 9 + j * 10
}

@(export)
odin_fsum10 :: proc "c" (a: f64, b: f32, c: f64, d: f32, e: f64, f: f32, g: f64, h: f32, i: f64, j: f32) -> f64 {
	printf("O fsum10 got %g %g %g %g %g %g %g %g %g %g\n", a, b, c, d, e, f, g, h, i, j)
	return a + f64(b) + c + f64(d) + e + f64(f) + g + f64(h) + i + f64(j)
}

@(export)
odin_small :: proc "c" (a: i8, b: u8, c: i16, d: u16, e: bool) -> i32 {
	printf("O small got %d %u %d %u %d\n", a, b, c, d, e)
	r := i32(a) + i32(b) + i32(c) + i32(d)
	return r if e else -r
}

@(export)
odin_mixed :: proc "c" (a: i32, b: f64, c: i8, d: f32, e: u64, f: f64, g: u16, h: f32,
                        i: i64, j: f64, k: bool, l: f32, m: i16, n: f64, o: u8, p: f32,
                        q: i32, r: f64) -> f64 {
	printf("O mixed ints: %d %d %llu %u %lld %d %d %u %d\n", a, c, e, g, i, k, m, o, q)
	printf("O mixed floats: %g %g %g %g %g %g %g %g %g\n", b, d, f, h, j, l, n, p, r)
	return f64(a) + b + f64(c) + f64(d) + f + f64(g) + f64(h) + j + f64(l) + f64(m) + n + f64(o) + f64(p) + f64(q) + r
}

@(export)
odin_ret_i8 :: proc "c" (x: i32) -> i8 { return i8(x) }

@(export)
odin_ret_u8 :: proc "c" (x: i32) -> u8 { return u8(x) }

@(export)
odin_ret_i16 :: proc "c" (x: i32) -> i16 { return i16(x) }

@(export)
odin_ret_u16 :: proc "c" (x: i32) -> u16 { return u16(x) }

@(export)
odin_ret_bool :: proc "c" (x: i32) -> bool { return x % 2 == 1 }

@(export)
odin_ret_f32 :: proc "c" (x: f64) -> f32 { return f32(x * 3) }

notes: i32 = 0

@(export)
odin_note :: proc "c" (tag: i32) {
	notes += tag
	printf("O note %d (total %d)\n", tag, notes)
}

@(export)
odin_countdown :: proc "c" (n: i32) -> i32 {
	printf("O countdown %d\n", n)
	if n <= 0 { return 0 }
	return 10 + c_countdown(n - 1)
}

main :: proc() {
	for round: i32 = 1; round <= 2; round += 1 {
		r := c_drive(round)
		printf("O drive(%d) -> %lld\n", round, r)
	}
	printf("O countdown result %d\n", c_countdown(5))
	printf("O notes=%d\n", notes)
}
