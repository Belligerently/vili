// Tests u64 arithmetic: + - * / % unary minus and wrapping overflow at 64 bits (unsigned).
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

main :: proc() {
	max: u64 = 0xFFFF_FFFF_FFFF_FFFF
	zero: u64 = 0
	one: u64 = 1
	printf("max+1=%llu zero-1=%llu -one=%llu\n", max + one, zero - one, -one)
	a: u64 = 0x1_0000_0000
	printf("a*a=%llu (a-1)*(a+1)=%llu\n", a * a, (a - 1) * (a + 1))
	c: u64 = 18000000000000000000
	d: u64 = 7
	printf("c/d=%llu c%%d=%llu c*d=%llu d-c=%llu c+c=%llu\n", c / d, c % d, c * d, d - c, c + c)
	printf("max/3=%llu max%%10=%llu max/max=%llu\n", max / 3, max % 10, max / max)

	// FNV-1a style hashing over 0..99
	h: u64 = 14695981039346656037
	for i: u64 = 0; i < 100; i += 1 {
		h ~= i
		h *= 1099511628211
	}
	printf("fnv=%llu hex=%llx\n", h, h)
	x: u64 = 10
	x -= 11
	printf("x -> %llu\n", x)
	x *= x
	printf("x*x -> %llu\n", x)
	printf("cmp: %d %d %d\n", c > d, d - c < d, zero - one == max)
}
