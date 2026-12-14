// Tests unsigned division and remainder at each unsigned width, including values with the high bit set.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

du8 :: proc(a, b: u8) { printf("u8 %u/%u=%u %%=%u %%%%=%u\n", a, b, a / b, a % b, a %% b) }
du16 :: proc(a, b: u16) { printf("u16 %u/%u=%u %%=%u %%%%=%u\n", a, b, a / b, a % b, a %% b) }
du32 :: proc(a, b: u32) { printf("u32 %u/%u=%u %%=%u %%%%=%u\n", a, b, a / b, a % b, a %% b) }
du64 :: proc(a, b: u64) { printf("u64 %llu/%llu=%llu %%=%llu %%%%=%llu\n", a, b, a / b, a % b, a %% b) }

main :: proc() {
	du8(255, 2); du8(255, 255); du8(128, 3); du8(7, 200); du8(0, 9)
	du16(65535, 256); du16(40000, 3); du16(32768, 32767)
	du32(4294967295, 10); du32(3000000000, 7); du32(2147483648, 2147483647); du32(5, 4294967295)
	du64(18446744073709551615, 10); du64(9223372036854775808, 3); du64(12345678901234567890, 1000000007)
	du64(1, 18446744073709551615)

	// decimal digits of u64 max via repeated division
	v: u64 = 0xFFFF_FFFF_FFFF_FFFF
	digits := 0
	rev: u64 = 0
	for v > 0 {
		rev = rev * 10 + v % 10
		v /= 10
		digits += 1
	}
	printf("digits=%lld rev(wrapped)=%llu\n", digits, rev)

	// u32 base conversion via / and %
	n: u32 = 0xCAFEBABE
	printf("base7:")
	for n != 0 {
		printf(" %u", n % 7)
		n /= 7
	}
	printf("\n")
	x: uint = 1000
	x %= 33
	printf("uint %%= -> %llu\n", x)
}
