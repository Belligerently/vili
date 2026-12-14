// Tests int/uint/uintptr (64-bit) arithmetic, wrapping, and mixing with untyped constants.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

sum_to :: proc(n: int) -> int {
	s := 0
	for i := 1; i <= n; i += 1 {
		s += i
	}
	return s
}

main :: proc() {
	a := 1000000
	b := 3000000
	printf("a*b=%lld a-b=%lld b/a=%lld b%%7=%lld\n", a * b, a - b, b / a, b % 7)
	printf("sum_to(100000)=%lld\n", sum_to(100000))
	big: int = 9223372036854775807
	printf("big+1=%lld -big=%lld big*big=%lld\n", big + 1, -big, big * big)

	u: uint = 0
	u -= 1
	printf("u=%llu u/2=%llu u+2=%llu\n", u, u / 2, u + 2)
	v: uint = 12345678901234567890
	printf("v*3=%llu v%%1000=%llu\n", v * 3, v % 1000)

	p: uintptr = 0x1000
	p += 0x234
	p *= 2
	printf("p=%llx\n", p)

	n := 17
	n *= n
	n -= 1000
	printf("n=%lld -n=%lld\n", n, -n)
	n /= -3
	printf("n/=-3 -> %lld\n", n)
	n %= 7
	printf("n%%=7 -> %lld\n", n)
	printf("ldx: %ld %lu\n", a - b, u)
}
