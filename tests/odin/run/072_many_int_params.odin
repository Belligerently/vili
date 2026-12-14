// Tests procedures with 10+ integer parameters of various widths (stack-passed args) and their results.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

sum12 :: proc(a, b, c, d, e, f, g, h, i, j, k, l: i64) -> i64 {
	return a + 2 * b + 3 * c + 4 * d + 5 * e + 6 * f + 7 * g + 8 * h + 9 * i + 10 * j + 11 * k + 12 * l
}

print10 :: proc(a, b, c, d, e, f, g, h, i, j: i32) {
	printf("%d %d %d %d %d %d %d %d %d %d\n", a, b, c, d, e, f, g, h, i, j)
}

last_of_16 :: proc(a1, a2, a3, a4, a5, a6, a7, a8, a9, a10, a11, a12, a13, a14, a15, a16: int) -> int {
	return a16 * 1000 + a15 * 100 + a9 * 10 + a1
}

mixed_widths :: proc(a: i8, b: u8, c: i16, d: u16, e: i32, f: u32, g: i64, h: u64, i: i8, j: u8, k: i16, l: u16) -> i64 {
	printf("mw: %d %u %d %u %d %u %lld %llu %d %u %d %u\n", a, b, c, d, e, f, g, h, i, j, k, l)
	return i64(a) + i64(b) + i64(c) + i64(d) + i64(e) + i64(f) + g + i64(h) + i64(i) + i64(j) + i64(k) + i64(l)
}

c_sum11 :: proc "c" (a, b, c, d, e, f, g, h, i, j, k: u32) -> u32 {
	return a ~ b ~ c ~ d ~ e ~ f ~ g ~ h ~ i ~ j ~ (k << 1)
}

pass_through :: proc(a, b, c, d, e, f, g, h, i, j: i64) -> i64 {
	// forward the stack-passed arguments to another call in a different order
	return sum12(j, i, h, g, f, e, d, c, b, a, j, a)
}

main :: proc() {
	printf("sum12=%lld\n", sum12(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12))
	printf("sum12 neg=%lld\n", sum12(-1, -2, -3, -4, -5, -6, -7, -8, -9, -10, -11, -9223372036854775807))
	print10(1, -2, 3, -4, 5, -6, 7, -8, 2147483647, -2147483648)
	printf("last_of_16=%lld\n", last_of_16(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16))
	r := mixed_widths(-1, 255, -32768, 65535, -2147483648, 4294967295, -9223372036854775807, 18446744073709551615, -128, 128, 32767, 32768)
	printf("mixed_widths=%lld\n", r)
	printf("c_sum11=%x\n", c_sum11(1, 2, 4, 8, 16, 32, 64, 128, 256, 512, 0x8000_0000))
	printf("pass_through=%lld\n", pass_through(1, 2, 3, 4, 5, 6, 7, 8, 9, 10))
	x: i64 = 100
	printf("vars: %lld\n", sum12(x, x + 1, x + 2, x + 3, x + 4, x + 5, x + 6, x + 7, x + 8, x + 9, x + 10, x + 11))
}
