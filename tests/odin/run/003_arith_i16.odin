// Tests i16 arithmetic: + - * / % unary minus and wrapping overflow at 16 bits.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

main :: proc() {
	max: i16 = 32767
	min: i16 = -32768
	one: i16 = 1
	printf("max+1=%d min-1=%d -min=%d\n", max + one, min - one, -min)
	a: i16 = 300
	b: i16 = 300
	printf("300*300=%d\n", a * b)
	c: i16 = -1000
	d: i16 = 77
	printf("c/d=%d c%%d=%d c*d=%d c-d=%d c+d=%d\n", c / d, c % d, c * d, c - d, c + d)
	printf("d/c=%d d%%c=%d\n", d / c, d % c)

	x: i16 = 32000
	x += 1000
	printf("x+=1000 -> %d\n", x)
	x -= 2000
	printf("x-=2000 -> %d\n", x)
	x *= -3
	printf("x*=-3 -> %d\n", x)
	x /= 7
	printf("x/=7 -> %d\n", x)
	x %= 100
	printf("x%%=100 -> %d\n", x)

	f: i16 = 1
	for i := 0; i < 20; i += 1 {
		f *= 5
		printf("%d ", f)
	}
	printf("\n")
	printf("cmp: %d %d %d\n", c < d, min < max, max + one < max)
}
