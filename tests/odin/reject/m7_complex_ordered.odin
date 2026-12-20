// expect-error: invalid-op
// M7: '<' on complex values (not ordered) (matches the official compiler's message and position).
package main

main :: proc() {
	x := f32(3)
	a := complex(x, 2)
	b := complex(x, 1)
	_ = a < b
}
