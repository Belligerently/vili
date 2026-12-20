// expect-error: type-mismatch
// M7: complex() of integers (matches the official compiler's message and position).
package main

main :: proc() {
	x := 3
	c := complex(x, x)
	_ = c
}
