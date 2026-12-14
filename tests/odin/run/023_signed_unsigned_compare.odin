// Tests that comparisons depend on signedness: the same bit patterns compared as signed vs unsigned.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

cmp_i8 :: proc(a, b: i8) {
	printf("i8 %d,%d: < %d <= %d > %d >= %d == %d != %d | as u8: < %d > %d\n",
		a, b, a < b, a <= b, a > b, a >= b, a == b, a != b, u8(a) < u8(b), u8(a) > u8(b))
}

cmp_i16 :: proc(a, b: i16) {
	printf("i16 %d,%d: < %d > %d | as u16: < %d > %d\n", a, b, a < b, a > b, u16(a) < u16(b), u16(a) > u16(b))
}

cmp_i32 :: proc(a, b: i32) {
	printf("i32 %d,%d: < %d >= %d | as u32: < %d >= %d\n", a, b, a < b, a >= b, u32(a) < u32(b), u32(a) >= u32(b))
}

cmp_i64 :: proc(a, b: i64) {
	printf("i64 %lld,%lld: < %d > %d | as u64: < %d > %d\n", a, b, a < b, a > b, u64(a) < u64(b), u64(a) > u64(b))
}

main :: proc() {
	cmp_i8(-1, 1); cmp_i8(-128, 127); cmp_i8(5, 5); cmp_i8(0, -1)
	cmp_i16(-1, 1); cmp_i16(-32768, 32767); cmp_i16(100, -100)
	cmp_i32(-1, 0); cmp_i32(-2147483648, 2147483647); cmp_i32(7, -7); cmp_i32(-5, -6)
	cmp_i64(-1, 1); cmp_i64(-9223372036854775808, 9223372036854775807); cmp_i64(3, 3)

	// unsigned loop counting down must terminate via wrap
	n: u32 = 5
	count := 0
	for i := n; i < n + 1; i -= 1 {
		count += 1
		if count > 100 { break }
	}
	printf("countdown iterations=%lld\n", count)
	// int vs uint ordering
	x: int = -1
	y: uint = 1
	printf("int(-1)<int(1)=%d uint(-1)<uint(1)=%d\n", x < int(y), uint(x) < y)
	// widened comparisons
	p: u8 = 200
	q: i8 = -56
	printf("u8 200 vs i8 -56: i16 eq %d u8 eq %d i8 eq %d\n", i16(p) == i16(q), p == u8(q), i8(p) == q)
	// sign test helpers
	vals: i32 = -3
	for k := 0; k < 7; k += 1 {
		s := vals > 0 ? 1 : (vals < 0 ? -1 : 0)
		printf("sign(%d)=%lld unsigned_big=%d\n", vals, s, u32(vals) > 0x7FFFFFFF)
		vals += 1
	}
}
