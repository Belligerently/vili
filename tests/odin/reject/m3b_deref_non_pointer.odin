// expect-error: invalid-op
// Dereferencing a non-pointer.
package main

main :: proc() {
	x := 1
	y := x^
	_ = y
}
