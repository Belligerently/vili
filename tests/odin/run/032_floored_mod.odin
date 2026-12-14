// Tests floored remainder %% versus truncated % with negative operands at every signed width.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

m8 :: proc(a, b: i8) { printf("i8 %d,%d: %% %d %%%% %d\n", a, b, a % b, a %% b) }
m16 :: proc(a, b: i16) { printf("i16 %d,%d: %% %d %%%% %d\n", a, b, a % b, a %% b) }
m32 :: proc(a, b: i32) { printf("i32 %d,%d: %% %d %%%% %d\n", a, b, a % b, a %% b) }
m64 :: proc(a, b: i64) { printf("i64 %lld,%lld: %% %lld %%%% %lld\n", a, b, a % b, a %% b) }

main :: proc() {
	m8(7, 3); m8(-7, 3); m8(7, -3); m8(-7, -3); m8(-128, 3); m8(127, -128); m8(-128, 127); m8(-1, 127)
	m16(10, 4); m16(-10, 4); m16(10, -4); m16(-10, -4); m16(-32768, 7); m16(32767, -2)
	m32(13, 5); m32(-13, 5); m32(13, -5); m32(-13, -5); m32(-2147483648, 3); m32(2147483647, -2147483648)
	m64(1, 2); m64(-1, 2); m64(1, -2); m64(-1, -2); m64(-9223372036854775808, 9223372036854775807)
	m64(9223372036854775807, -9223372036854775808)
	m64(-9223372036854775807, 10)

	// table: a %% 4 for a in -9..=9
	for a := -9; a <= 9; a += 1 {
		printf("%lld ", a %% 4)
	}
	printf("\n")
	for a := -9; a <= 9; a += 1 {
		printf("%lld ", a %% -4)
	}
	printf("\n")
	// %% result always has divisor's sign (or zero)
	bad := 0
	for a: i32 = -50; a <= 50; a += 1 {
		for b: i32 = -9; b <= 9; b += 1 {
			if b == 0 { continue }
			r := a %% b
			if r != 0 && (r < 0) != (b < 0) { bad += 1 }
			if r != ((a % b) + b) % b { bad += 100 }
		}
	}
	printf("bad=%lld\n", bad)
	// wrap a counter into range with %%
	pos: i32 = 3
	for step := 0; step < 8; step += 1 {
		pos = (pos - 5) %% 7
		printf("%d ", pos)
	}
	printf("\n")
}
