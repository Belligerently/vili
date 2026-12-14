// expect-error: const-overflow
// Rounds up to +inf as f32: halfway between f32 max and 2^128 (ties-to-even goes up).
package main

main :: proc() {
	x: f32 = 340282356779733661637539395458142568448.0
	_ = x
}
