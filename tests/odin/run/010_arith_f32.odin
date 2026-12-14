// Tests f32 arithmetic, precision loss vs f64, compound assignment and comparisons.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

avg3 :: proc(a, b, c: f32) -> f32 { return (a + b + c) / 3 }

main :: proc() {
	a: f32 = 1.5
	b: f32 = 0.1
	printf("a+b=%.9f a-b=%.9f a*b=%.9f a/b=%.9f\n", a + b, a - b, a * b, a / b)
	printf("-a=%f +a=%f\n", -a, +a)
	s: f32 = 0
	for i := 0; i < 1000; i += 1 {
		s += 0.1
	}
	printf("sum 0.1 x1000 (f32)=%.6f\n", s)
	big: f32 = 16777216
	printf("2^24+1=%.1f\n", big + 1)
	printf("avg3=%.7f\n", avg3(1, 2, 4))
	x: f32 = 100
	x *= 1.25
	x -= 0.5
	x /= 3
	printf("x=%.7f\n", x)
	printf("cmp: %d %d %d %d\n", a > b, a < b, a == 1.5, b == 0.1)
	third: f32 = 1.0 / 3.0
	printf("third=%.10f e=%e g=%g\n", third, third, third)
	f: f32 = 1
	for i := 0; i < 30; i += 1 {
		f *= 2.5
	}
	printf("2.5^30=%e\n", f)
}
