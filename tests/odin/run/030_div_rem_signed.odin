// Tests truncated signed division and remainder (/ and %) with all sign combinations at each signed width.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

dr8 :: proc(a, b: i8) { printf("i8 %d/%d=%d %d%%%d=%d\n", a, b, a / b, a, b, a % b) }
dr16 :: proc(a, b: i16) { printf("i16 %d/%d=%d %d%%%d=%d\n", a, b, a / b, a, b, a % b) }
dr32 :: proc(a, b: i32) { printf("i32 %d/%d=%d %d%%%d=%d\n", a, b, a / b, a, b, a % b) }
dr64 :: proc(a, b: i64) { printf("i64 %lld/%lld=%lld %lld%%%lld=%lld\n", a, b, a / b, a, b, a % b) }
drint :: proc(a, b: int) { printf("int %lld/%lld=%lld %lld%%%lld=%lld\n", a, b, a / b, a, b, a % b) }

main :: proc() {
	dr8(7, 2); dr8(-7, 2); dr8(7, -2); dr8(-7, -2)
	dr8(127, 10); dr8(-128, 10); dr8(-128, 127); dr8(1, 127); dr8(0, -5)
	dr16(7, 3); dr16(-7, 3); dr16(7, -3); dr16(-7, -3)
	dr16(-32768, 1000); dr16(32767, -256)
	dr32(17, 5); dr32(-17, 5); dr32(17, -5); dr32(-17, -5)
	dr32(-2147483648, 2); dr32(2147483647, -2147483648); dr32(-2147483648, 2147483647)
	dr64(100, 7); dr64(-100, 7); dr64(100, -7); dr64(-100, -7)
	dr64(-9223372036854775808, 10); dr64(9223372036854775807, 1000000007)
	drint(1, 1); drint(-1, 1); drint(5, 10); drint(-5, 10)

	// identity: (a/b)*b + a%b == a
	ok := true
	for a: i32 = -20; a <= 20; a += 1 {
		for b: i32 = -6; b <= 6; b += 1 {
			if b == 0 { continue }
			if (a / b) * b + a % b != a { ok = false }
		}
	}
	printf("identity ok=%d\n", ok)

	// compound /= and %=
	x: i64 = -1000003
	x /= 10
	printf("x/=10 -> %lld\n", x)
	x %= 7
	printf("x%%=7 -> %lld\n", x)
	y: i8 = -100
	y /= 3
	printf("y/=3 -> %d\n", y)
	y %= 5
	printf("y%%=5 -> %d\n", y)
}
