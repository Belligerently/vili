// Tests i32 arithmetic: + - * / % unary minus and wrapping overflow at 32 bits.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

fact32 :: proc(n: i32) -> i32 {
	r: i32 = 1
	for i: i32 = 2; i <= n; i += 1 {
		r *= i
	}
	return r
}

main :: proc() {
	max: i32 = 2147483647
	min: i32 = -2147483648
	one: i32 = 1
	printf("max+1=%d min-1=%d -min=%d max*2=%d\n", max + one, min - one, -min, max * 2)
	a: i32 = 65536
	e: i32 = 46341
	printf("65536*65536=%d 46341*46341=%d\n", a * a, e * e)
	c: i32 = -123456789
	d: i32 = 1000
	printf("c/d=%d c%%d=%d c*d=%d c-d=%d\n", c / d, c % d, c * d, c - d)
	for n: i32 = 10; n <= 16; n += 1 {
		printf("fact(%d)=%d\n", n, fact32(n))
	}
	x: i32 = 2000000000
	x += x
	printf("x+=x -> %d\n", x)
	x -= 2147483647
	printf("x-=max -> %d\n", x)
	x *= -7
	printf("x*=-7 -> %d\n", x)
	x = -x
	printf("-x -> %d\n", x)
	printf("cmp: %d %d %d\n", c < d, max + one < 0, min == -min)
}
