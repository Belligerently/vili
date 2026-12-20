// expect-error: type-mismatch
// M7: '**' needs a struct or fixed array (upstream message).
package main

main :: proc() {
	x := 3
	a := **x
	_ = a
}
