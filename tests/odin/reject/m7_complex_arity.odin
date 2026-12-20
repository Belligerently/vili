// expect-error: arg-count
// M7: complex() with one argument (matches the official compiler's message and position).
package main

main :: proc() {
	x := f32(3)
	b := complex(x)
	_ = b
}
