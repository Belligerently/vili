// expect-error: invalid-op
// M5.5 final audit: too few bare elements in an enumerated array literal.
package main

E :: enum {A, B, C}

main :: proc() {
	a := [E]int{1, 2}
	_ = a
}
