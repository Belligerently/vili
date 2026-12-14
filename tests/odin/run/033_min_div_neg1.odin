// Tests MIN / -1, MIN % -1 and MIN %% -1 at every signed width (wraps to MIN / gives 0, no trap).
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

d8 :: proc(a, b: i8) -> i8 { return a / b }
r8 :: proc(a, b: i8) -> i8 { return a % b }
d16 :: proc(a, b: i16) -> i16 { return a / b }
r16 :: proc(a, b: i16) -> i16 { return a % b }
d32 :: proc(a, b: i32) -> i32 { return a / b }
r32 :: proc(a, b: i32) -> i32 { return a % b }
d64 :: proc(a, b: i64) -> i64 { return a / b }
r64 :: proc(a, b: i64) -> i64 { return a % b }

main :: proc() {
	printf("i8:  %d %d\n", d8(-128, -1), r8(-128, -1))
	printf("i16: %d %d\n", d16(-32768, -1), r16(-32768, -1))
	printf("i32: %d %d\n", d32(-2147483648, -1), r32(-2147483648, -1))
	printf("i64: %lld %lld\n", d64(-9223372036854775808, -1), r64(-9223372036854775808, -1))

	m1: int = -1
	mn: int = -9223372036854775808
	printf("int: %lld %lld %lld\n", mn / m1, mn % m1, mn %% m1)
	a: i8 = -128
	b: i8 = -1
	printf("i8 floored: %d\n", a %% b)
	c: i32 = -2147483648
	c /= -1
	printf("i32 /= -1 -> %d\n", c)
	c %= -1
	printf("i32 %%= -1 -> %d\n", c)
	e: i16 = -32768
	e %%= -1
	printf("i16 %%%%= -1 -> %d\n", e)
	// neighbouring values still behave normally
	printf("i8: %d %d %d\n", d8(-127, -1), d8(-128, 1), r8(-127, -1))
	printf("i64: %lld %lld\n", d64(-9223372036854775807, -1), d64(-9223372036854775808, 2))
}
