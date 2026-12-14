// Tests << and >> on i64, u64, int and uint with runtime amounts 0, 63, 64, 65, 127, 128 and huge.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

show :: proc(n: u64) {
	a: i64 = -1
	b: i64 = 0x0123_4567_89AB_CDEF
	c: i64 = -9223372036854775808
	d: u64 = 0xFFFF_FFFF_FFFF_FFFF
	e: int = -12345
	f: uint = 0x8000_0000_0000_0000
	printf("n=%llu: i64 %lld %lld | %llx %llx | %lld %lld | u64 %llx %llx | int %lld %lld | uint %llx %llx\n", n,
		a << n, a >> n, b << n, b >> n, c << n, c >> n, d << n, d >> n, e << n, e >> n, f << n, f >> n)
}

main :: proc() {
	show(0)
	show(1)
	show(4)
	show(31)
	show(32)
	show(63)
	show(64)
	show(65)
	show(127)
	show(128)
	show(0xFFFF_FFFF_FFFF_FFFF)
	show(0x1_0000_0001)

	// different unsigned types as amounts on 64-bit values
	x: i64 = 0x7F
	n8: u8 = 60
	n16: u16 = 61
	n32: u32 = 62
	nu: uint = 63
	printf("%llx %llx %llx %llx\n", x << n8, x << n16, x << n32, x << nu)
	n8 = 200
	printf("u8 amount 200: %lld %lld\n", x << n8, -x >> n8)
	// shift by amount computed at runtime
	y: u64 = 1
	for i: uint = 0; i < 70; i += 9 {
		printf("1<<%llu=%llu ", i, y << i)
	}
	printf("\n")
}
