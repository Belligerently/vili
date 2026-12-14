// Tests ternary expressions c ? a : b and a if c else b: types, nesting, side effects (only chosen branch runs).
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

side :: proc(tag: i32, v: i32) -> i32 {
	printf("side%d ", tag)
	return v
}

abs32 :: proc(x: i32) -> i32 { return -x if x < 0 else x }
max64 :: proc(a, b: i64) -> i64 { return a > b ? a : b }
min_u8 :: proc(a, b: u8) -> u8 { return a if a < b else b }
clamp :: proc(x, lo, hi: f64) -> f64 { return lo if x < lo else (hi if x > hi else x) }

sign :: proc(x: i32) -> i32 {
	return x > 0 ? 1 : x < 0 ? -1 : 0
}

main :: proc() {
	printf("abs32: %d %d %d %d\n", abs32(-5), abs32(7), abs32(0), abs32(-2147483648))
	printf("max64: %lld %lld\n", max64(-1, -2), max64(9223372036854775807, 0))
	printf("min_u8: %u %u\n", min_u8(200, 100), min_u8(0, 255))
	printf("clamp: %f %f %f\n", clamp(-1, 0, 1), clamp(0.25, 0, 1), clamp(5, 0, 1))
	printf("sign: %d %d %d\n", sign(-9), sign(0), sign(9))
	// only the selected branch is evaluated
	t := true
	f := false
	r := side(1, 10) if t else side(2, 20)
	printf("r=%d\n", r)
	r = f ? side(3, 30) : side(4, 40)
	printf("r=%d\n", r)
	r = side(5, 50) if f else (side(6, 60) if t else side(7, 70))
	printf("r=%d\n", r)
	// ternaries with different scalar types
	b: u16 = 1000 if t else 2000
	fl: f32 = t ? 0.5 : 1.5
	bb := f ? false : true
	ch: rune = 'y' if t else 'n'
	printf("b=%u fl=%f bb=%d ch=%c\n", b, fl, bb, ch)
	// ternary as call argument and in arithmetic
	total := 0
	for i := 0; i < 10; i += 1 {
		total += (i % 2 == 0 ? i : -i) * (1 if i < 5 else 10)
	}
	printf("total=%lld\n", total)
	// fizzbuzz-like using nested ternaries returning codes
	for i := 1; i <= 15; i += 1 {
		code := 3 if i % 15 == 0 else (1 if i % 3 == 0 else (2 if i % 5 == 0 else 0))
		printf("%lld", code)
	}
	printf("\n")
	// ternary in a condition
	if (t ? 1 : 0) + (f ? 1 : 0) == 1 { printf("one true\n") }
}
