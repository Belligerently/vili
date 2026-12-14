// Tests printf with many varargs (well over 8), mixing ints and floats, so arguments spill to the stack.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

main :: proc() {
	printf("%d %d %d %d %d %d %d %d %d %d %d %d\n", i32(1), i32(2), i32(3), i32(4), i32(5), i32(6), i32(7), i32(8), i32(9), i32(10), i32(11), i32(12))
	printf("%lld %lld %lld %lld %lld %lld %lld %lld %lld %lld\n", 1, -2, 3, -4, 5, -6, 7, -8, 9223372036854775807, -9223372036854775807)
	printf("%.1f %.1f %.1f %.1f %.1f %.1f %.1f %.1f %.1f %.1f %.1f\n", 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0)
	a: i32 = -1
	b: f64 = 0.5
	c: u64 = 18446744073709551615
	d: f32 = -2.25
	e: i8 = -7
	f: u16 = 65535
	g: bool = true
	h: i64 = -1234567890123
	printf("mix: %d %f %llu %f %d %u %d %lld %d %f %llu %f %d %u %d %lld\n", a, b, c, d, e, f, g, h, a, b, c, d, e, f, g, h)
	n := printf("%d|%f|%d|%f|%d|%f|%d|%f|%d|%f|%d|%f|%d|%f|%d|%f|%d|%f\n",
		i32(1), 1.5, i32(2), 2.5, i32(3), 3.5, i32(4), 4.5, i32(5), 5.5, i32(6), 6.5, i32(7), 7.5, i32(8), 8.5, i32(9), 9.5)
	printf("printf returned %d\n", n)
	x: i32 = 100
	y: f64 = 0.125
	printf("exprs: %d %d %d %f %f %f %d %f %d %f %d %f\n", x + 1, x * 2, x - 300, y * 2, y + 1, -y, x / 3, y / 3, x % 7, y * y, -x, f64(x) * y)
	// runes, bools and small ints interleaved with 64-bit values
	printf("%c %lld %c %d %c %f %c %u %c\n", 'a', i64(-1), 'b', true, 'c', 2.5, 'd', u8(200), 'e')
}
