// Tests i8 arithmetic: + - * / % unary minus and wrapping overflow at 8 bits.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

add8 :: proc(a, b: i8) -> i8 { return a + b }
sub8 :: proc(a, b: i8) -> i8 { return a - b }
mul8 :: proc(a, b: i8) -> i8 { return a * b }
neg8 :: proc(a: i8) -> i8 { return -a }

main :: proc() {
	max: i8 = 127
	min: i8 = -128
	one: i8 = 1
	printf("max+1=%d min-1=%d\n", max + one, min - one)
	printf("add8(100,100)=%d sub8(-100,100)=%d\n", add8(100, 100), sub8(-100, 100))
	printf("mul8(16,16)=%d mul8(-128,-1)=%d mul8(127,127)=%d\n", mul8(16, 16), mul8(-128, -1), mul8(127, 127))
	printf("neg8(min)=%d neg8(max)=%d neg8(0)=%d\n", neg8(min), neg8(max), neg8(0))
	printf("-min=%d\n", -min)

	x: i8 = 120
	x += 10
	printf("x+=10 -> %d\n", x)
	x -= 10
	printf("x-=10 -> %d\n", x)
	x *= 3
	printf("x*=3 -> %d\n", x)
	x = -x
	printf("x=-x -> %d\n", x)

	a: i8 = -7
	b: i8 = 2
	printf("a/b=%d a%%b=%d a*b=%d a-b=%d a+b=%d\n", a / b, a % b, a * b, a - b, a + b)
	printf("cmp: %d %d %d %d\n", a < b, a > b, a == a, a != b)

	// accumulate with wraparound
	acc: i8 = 0
	for i := 0; i < 50; i += 1 {
		acc += 7
	}
	printf("acc=%d\n", acc)
	prod: i8 = 1
	for i := 0; i < 10; i += 1 {
		prod *= 3
		printf("%d ", prod)
	}
	printf("\n")
}
