// Tests u8 arithmetic: + - * / % unary minus and wrapping overflow at 8 bits (unsigned).
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

addu8 :: proc(a, b: u8) -> u8 { return a + b }
subu8 :: proc(a, b: u8) -> u8 { return a - b }
mulu8 :: proc(a, b: u8) -> u8 { return a * b }

main :: proc() {
	max: u8 = 255
	zero: u8 = 0
	one: u8 = 1
	printf("max+1=%u zero-1=%u\n", max + one, zero - one)
	printf("addu8(200,100)=%u subu8(5,10)=%u mulu8(16,16)=%u mulu8(255,255)=%u\n",
		addu8(200, 100), subu8(5, 10), mulu8(16, 16), mulu8(255, 255))
	printf("-one=%u -max=%u -zero=%u\n", -one, -max, -zero)

	x: u8 = 250
	x += 10
	printf("x+=10 -> %u\n", x)
	x -= 5
	printf("x-=5 -> %u\n", x)
	x *= 200
	printf("x*=200 -> %u\n", x)

	a: u8 = 200
	b: u8 = 7
	printf("a/b=%u a%%b=%u a*b=%u b-a=%u\n", a / b, a % b, a * b, b - a)
	printf("cmp: %d %d %d\n", a > b, a < b, (b - a) > a)

	// byte alias
	c: byte = 0xF0
	c += 0x20
	printf("byte: %u\n", c)

	acc: u8 = 0
	for i := 0; i < 300; i += 1 {
		acc += 1
	}
	printf("acc=%u\n", acc)
	h: u8 = 1
	for i := 0; i < 12; i += 1 {
		h = h * 31 + 7
		printf("%u ", h)
	}
	printf("\n")
}
