// expect-error: invalid-op
// M7: an indexed `[dynamic; N]T` literal element at or past N.
package main

main :: proc() {
	a := [dynamic; 2]int{3 = 1}
	_ = a
}
