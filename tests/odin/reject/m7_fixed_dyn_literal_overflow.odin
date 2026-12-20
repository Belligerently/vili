// expect-error: invalid-op
// M7: a positional `[dynamic; N]T` literal with more than N elements (upstream reports the literal first).
package main

main :: proc() {
	a := [dynamic; 2]int{1, 2, 3}
	_ = a
}
