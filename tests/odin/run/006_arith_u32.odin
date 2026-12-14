// Tests u32 arithmetic: + - * / % unary minus and wrapping overflow at 32 bits (unsigned).
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

main :: proc() {
	max: u32 = 0xFFFF_FFFF
	zero: u32 = 0
	one: u32 = 1
	printf("max+1=%u zero-1=%u -one=%u -max=%u\n", max + one, zero - one, -one, -max)
	a: u32 = 65536
	printf("a*a=%u (a-1)*(a+1)=%u\n", a * a, (a - 1) * (a + 1))
	c: u32 = 4000000000
	d: u32 = 3
	printf("c/d=%u c%%d=%u c*d=%u d-c=%u c+c=%u\n", c / d, c % d, c * d, d - c, c + c)
	printf("hex: %x %x\n", c * d, d - c)

	x: u32 = 1
	for i := 0; i < 40; i += 1 {
		x *= 3
	}
	printf("3^40 mod 2^32=%u\n", x)
	x += 0x8000_0000
	printf("x+=2^31 -> %u\n", x)
	x -= 0xFFFF_FFFF
	printf("x-=max -> %u\n", x)
	x /= 10
	printf("x/=10 -> %u\n", x)
	x %= 1000
	printf("x%%=1000 -> %u\n", x)
	printf("cmp: %d %d %d\n", c > d, d - c < d, max > c)
}
