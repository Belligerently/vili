// Tests f64/f32 numerics: Newton sqrt, Kahan vs naive summation, series for e and pi, a 5-value sorting network.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

newton_sqrt :: proc(x: f64) -> f64 {
	if x <= 0 { return 0 }
	g := x if x > 1 else 1.0
	for i := 0; i < 60; i += 1 {
		g = 0.5 * (g + x / g)
	}
	return g
}

newton_sqrt32 :: proc(x: f32) -> f32 {
	g: f32 = x if x > 1 else 1
	for i := 0; i < 40; i += 1 {
		g = 0.5 * (g + x / g)
	}
	return g
}

main :: proc() {
	for k := 0; k <= 5; k += 1 {
		v := f64(k * k * 7 + 2)
		printf("sqrt(%g)=%.15f f32=%.7f\n", v, newton_sqrt(v), newton_sqrt32(f32(v)))
	}
	// naive vs Kahan summation of 0.1, one million times
	naive: f64 = 0
	sum: f64 = 0
	comp: f64 = 0
	for i := 0; i < 1000000; i += 1 {
		naive += 0.1
		y := 0.1 - comp
		t := sum + y
		comp = (t - sum) - y
		sum = t
	}
	printf("naive=%.10f kahan=%.10f\n", naive, sum)
	// e by series
	e: f64 = 0
	term: f64 = 1
	for n := 1; n < 20; n += 1 {
		e += term
		term /= f64(n)
	}
	printf("e=%.15f\n", e)
	// pi by Leibniz (f32 and f64)
	pi64: f64 = 0
	pi32: f32 = 0
	sgn: f64 = 1
	for n := 0; n < 100000; n += 1 {
		pi64 += sgn / f64(2 * n + 1)
		pi32 += f32(sgn) / f32(2 * n + 1)
		sgn = -sgn
	}
	printf("pi64=%.12f pi32=%.7f\n", pi64 * 4, pi32 * 4)
	// sorting network on five scalars using parallel assignment
	a, b, c, d, f := 3.5, -1.25, 9.0, 0.0, -7.5
	if a > b { a, b = b, a }
	if d > f { d, f = f, d }
	if c > f { c, f = f, c }
	if c > d { c, d = d, c }
	if b > f { b, f = f, b }
	if a > d { a, d = d, a }
	if a > c { a, c = c, a }
	if b > d { b, d = d, b }
	if b > c { b, c = c, b }
	printf("sorted: %.2f %.2f %.2f %.2f %.2f\n", a, b, c, d, f)
	// comparisons across mixed-sign magnitudes
	x: f64 = -0.0001
	yv: f64 = 0.0001
	printf("cmp: %d %d %d %d\n", x < yv, -x == yv, x * x == yv * yv, x + yv == 0)
}
