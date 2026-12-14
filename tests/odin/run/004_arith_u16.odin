// Tests u16 arithmetic: + - * / % unary minus and wrapping overflow at 16 bits (unsigned).
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

main :: proc() {
	max: u16 = 65535
	zero: u16 = 0
	one: u16 = 1
	printf("max+1=%u zero-1=%u -one=%u\n", max + one, zero - one, -one)
	a: u16 = 256
	b: u16 = 256
	printf("256*256=%u 255*257=%u\n", a * b, (a - 1) * (b + 1))
	c: u16 = 60000
	d: u16 = 7
	printf("c/d=%u c%%d=%u c*d=%u d-c=%u\n", c / d, c % d, c * d, d - c)

	x: u16 = 65000
	x += 1000
	printf("x+=1000 -> %u\n", x)
	x -= 2000
	printf("x-=2000 -> %u\n", x)
	x *= 1234
	printf("x*=1234 -> %u\n", x)
	x /= 3
	printf("x/=3 -> %u\n", x)

	h: u16 = 5381
	for i: u16 = 0; i < 20; i += 1 {
		h = h * 33 + i
		printf("%u ", h)
	}
	printf("\n")
	printf("cmp: %d %d\n", d - c < c, max > zero)
}
