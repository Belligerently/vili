// expect-error: const-overflow
// Integer -> f32 overflows to inf.
package main

main :: proc() {
	x: f32 = 1 << 128
	_ = x
}
