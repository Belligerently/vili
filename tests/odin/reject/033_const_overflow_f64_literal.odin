// expect-error: const-overflow
// 1e309 is finite as an exact rational but overflows f64.
package main

main :: proc() {
	x: f64 = 1.0e309
	_ = x
}
