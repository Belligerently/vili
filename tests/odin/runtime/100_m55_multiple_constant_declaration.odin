// M5.5: was unsupported/028 (`A, B :: 1, 2`), supported since M5.5.
package main

A, B :: 1, 2

main :: proc() {
	_ = A + B
	assert(A == 1 && B == 2)
}
