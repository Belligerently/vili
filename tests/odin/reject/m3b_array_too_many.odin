// expect-error: invalid-op
package main

main :: proc() {
	a := [3]int{1, 2, 3, 4}
	_ = a
}
