// expect-error: invalid-op
// M7.5: a multi-value call that goes past the end of an array literal.
package main
two :: proc() -> (int, int) { return 1, 2 }
main :: proc() {
	a := [3]int{two(), two()}
	_ = a
}
