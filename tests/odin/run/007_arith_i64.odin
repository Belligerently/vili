// Tests i64 arithmetic: + - * / % unary minus and wrapping overflow at 64 bits.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

main :: proc() {
	max: i64 = 9223372036854775807
	min: i64 = -9223372036854775808
	one: i64 = 1
	printf("max+1=%lld min-1=%lld -min=%lld\n", max + one, min - one, -min)
	a: i64 = 4294967296
	printf("a*a=%lld (a+1)*(a+1)=%lld\n", a * a, (a + 1) * (a + 1))
	c: i64 = -987654321987
	d: i64 = 123456
	printf("c/d=%lld c%%d=%lld c*d=%lld c+d=%lld\n", c / d, c % d, c * d, c + d)
	x: i64 = 1
	for i := 0; i < 70; i += 1 {
		x *= 3
	}
	printf("3^70 wrapped=%lld\n", x)
	x += max
	printf("x+=max -> %lld\n", x)
	x -= min
	printf("x-=min -> %lld\n", x)
	x = -x
	printf("-x -> %lld\n", x)
	x /= 1000000007
	printf("x/=1e9+7 -> %lld\n", x)
	x %= 9973
	printf("x%%=9973 -> %lld\n", x)
	printf("cmp: %d %d %d\n", c < d, max + one < 0, min - one > 0)
	printf("hex: %llx %llx\n", min, max * 3)
}
