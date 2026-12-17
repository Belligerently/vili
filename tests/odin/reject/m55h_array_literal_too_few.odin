// expect-error: arg-count
// M5.5 final audit: positional elements must fill a fixed array (upstream "Expected 4 values").
package main

main :: proc() {
	a := [4]int{1, 2, 3}
	_ = a
}
