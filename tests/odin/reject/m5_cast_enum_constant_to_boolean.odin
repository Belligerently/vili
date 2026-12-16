// expect-error: type-mismatch
// M5: an enum constant is an integer constant, not representable as a boolean.
package main

Flag :: enum { A, B }

main :: proc() {
	x := b8(Flag.B)
	_ = x
}
