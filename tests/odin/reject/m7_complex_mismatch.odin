// expect-error: type-mismatch
// M7: complex() with f32 and f64 arguments (matches the official compiler's message and position).
package main

main :: proc() {
	a := f32(1)
	b := f64(2)
	c := complex(a, b)
	_ = c
}
