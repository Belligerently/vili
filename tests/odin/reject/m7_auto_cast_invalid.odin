// expect-error: type-mismatch
// M7: auto_cast follows the explicit-cast rules for the expected type.
package main

S :: struct { a: int }

main :: proc() {
	f := 1.5
	s: S = auto_cast f
	_ = s
}
