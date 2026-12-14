// Regression (found by `difftest gen`, M2): a runtime float divided by a constant zero is
// legal (IEEE result); only constant or integer dividends make it a compile error.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}

main :: proc() {
	x: f64 = 3
	y: f32 = -2
	z: f64 = 0
	printf("%g %g %g\n", x / 0.0, x / (f64(0.1) - f64(0.1)), f64(y / 0))
	printf("%d\n", i32(z / 0.0 != z / 0.0))
}
