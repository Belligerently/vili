// expect-error: invalid-op
// M5.5 final audit: an enumerated array literal takes only field = value elements.
package main

E :: enum {A, B, C}

main :: proc() {
	a := [E]int{1, 2, 3}
	_ = a
}
