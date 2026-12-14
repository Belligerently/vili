// expect-error: syntax
// Upstream caps |decimal exponent| at 65536 (BIG_RAT_MAX_DECIMAL_EXP).
package main

main :: proc() {
	x: f64 = 1.0e-70000
	_ = x
}
