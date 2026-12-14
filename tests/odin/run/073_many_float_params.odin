// Tests procedures with 10+ f64 and f32 parameters (exceeding float registers) and float results.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

wsum10 :: proc(a, b, c, d, e, f, g, h, i, j: f64) -> f64 {
	return a + 2 * b + 3 * c + 4 * d + 5 * e + 6 * f + 7 * g + 8 * h + 9 * i + 10 * j
}

show12f32 :: proc(a, b, c, d, e, f, g, h, i, j, k, l: f32) -> f32 {
	printf("%.2f %.2f %.2f %.2f %.2f %.2f %.2f %.2f %.2f %.2f %.2f %.2f\n", a, b, c, d, e, f, g, h, i, j, k, l)
	return l - a
}

mixed_floats :: proc(a: f32, b: f64, c: f32, d: f64, e: f32, f: f64, g: f32, h: f64, i: f32, j: f64, k: f32, l: f64) -> f64 {
	return f64(a) * l + b * f64(k) + f64(c) * j + d * f64(i) + f64(e) * h + f * f64(g)
}

c_avg9 :: proc "c" (a, b, c, d, e, f, g, h, i: f64) -> f64 {
	return (a + b + c + d + e + f + g + h + i) / 9
}

poly_eval :: proc(x, c0, c1, c2, c3, c4, c5, c6, c7, c8, c9: f64) -> f64 {
	return (((((((((c9 * x + c8) * x + c7) * x + c6) * x + c5) * x + c4) * x + c3) * x + c2) * x + c1) * x) + c0
}

main :: proc() {
	printf("wsum10=%f\n", wsum10(1, 2, 3, 4, 5, 6, 7, 8, 9, 10))
	printf("wsum10 frac=%.6f\n", wsum10(0.5, -0.25, 0.125, -1.5, 2.75, 1e-3, -1e3, 3.25, 0.1, -0.1))
	printf("show12f32 ret=%.3f\n", show12f32(1.5, 2.5, 3.5, 4.5, 5.5, 6.5, 7.5, 8.5, 9.5, 10.5, 11.5, -12.75))
	printf("mixed_floats=%.6f\n", mixed_floats(1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12))
	printf("c_avg9=%.6f\n", c_avg9(1, 2, 3, 4, 5, 6, 7, 8, 9.5))
	printf("poly(2)=%f poly(-0.5)=%f\n", poly_eval(2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1), poly_eval(-0.5, 1, -2, 3, -4, 5, -6, 7, -8, 9, -10))
	v: f64 = 0.1
	acc: f64 = 0
	for i := 0; i < 5; i += 1 {
		acc += wsum10(v, v, v, v, v, v, v, v, v, v)
		v *= 2
	}
	printf("acc=%.6f\n", acc)
}
