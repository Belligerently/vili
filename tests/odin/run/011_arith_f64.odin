// Tests f64 arithmetic, rounding, compound assignment, comparisons and printf float formats.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

poly :: proc(x: f64) -> f64 {
	return ((2 * x - 3) * x + 0.5) * x - 7
}

main :: proc() {
	a: f64 = 0.1
	b: f64 = 0.2
	printf("a+b=%.17f eq0.3=%d\n", a + b, a + b == 0.3)
	printf("a*b=%.17g a/b=%.17g b-a=%.17g\n", a * b, a / b, b - a)
	for i := -3; i <= 3; i += 1 {
		printf("poly(%lld)=%f\n", i, poly(f64(i)))
	}
	s: f64 = 0
	for k := 1; k <= 100000; k += 1 {
		kf := f64(k)
		s += 1.0 / (kf * kf)
	}
	printf("basel=%.12f\n", s)
	x: f64 = 1e300
	x *= 10
	printf("1e301=%e\n", x)
	x /= 1e310 / 1e10
	printf("x=%g\n", x)
	y: f64 = 2
	y -= 0.75
	y *= -4
	printf("y=%f -y=%f\n", y, -y)
	printf("cmp: %d %d %d %d\n", a < b, a >= b, y <= -5, y != -5)
	printf("fmt: %.0f %.1f %.3f %10.4f %-10.2f| %e %g %g\n", 2.5, 0.05, 1.0005, 3.14159265, 2.0, 123456789.0, 0.0001, 1e-5)
}
