// Tests left-to-right evaluation of call arguments with side effects, for Odin, "c" and foreign (printf) calls.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

seq: i64 = 0

tick :: proc(tag: i64) -> i64 {
	seq += 1
	printf("(%lld#%lld)", tag, seq)
	return seq * 10 + tag
}

three :: proc(a, b, c: i64) -> i64 {
	printf(" three(%lld,%lld,%lld)", a, b, c)
	return a * 10000 + b * 100 + c
}

c_three :: proc "c" (a, b, c: i64) -> i64 {
	return a - b - c
}

many :: proc(a, b, c, d, e, f, g, h, i, j: i64) -> i64 {
	return a + b * 2 + c * 3 + d * 4 + e * 5 + f * 6 + g * 7 + h * 8 + i * 9 + j * 10
}

main :: proc() {
	r := three(tick(1), tick(2), tick(3))
	printf(" -> %lld\n", r)
	r = c_three(tick(1), tick(2), tick(3))
	printf(" -> %lld\n", r)
	seq = 0
	printf(" printf args: %lld %lld %lld\n", tick(7), tick(8), tick(9))
	seq = 0
	r = many(tick(1), tick(2), tick(3), tick(4), tick(5), tick(6), tick(7), tick(8), tick(9), tick(10))
	printf(" many -> %lld\n", r)
	seq = 0
	r = three(three(tick(1), tick(2), tick(3)), tick(4), three(tick(5), tick(6), tick(7)))
	printf(" nested -> %lld\n", r)
	seq = 0
	r = three(tick(1) + tick(2), seq, tick(3))
	printf(" with global read -> %lld\n", r)
}
