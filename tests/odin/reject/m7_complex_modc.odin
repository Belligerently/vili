// expect-error: invalid-op
// M7: '%' on complex values (matches the official compiler's message and position).
package main

main :: proc() {
	x := f32(3)
	b := complex(x, 1)
	_ = b % b
}
