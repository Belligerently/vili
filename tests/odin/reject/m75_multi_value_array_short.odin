// expect-error: arg-count
// M7.5: a multi-value call counts its results towards the array literal's length.
package main
two :: proc() -> (int, int) { return 1, 2 }
main :: proc() {
	a := [5]int{two(), two()}
	_ = a
}
