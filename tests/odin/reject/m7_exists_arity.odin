// expect-error: arg-count
// M7: `#exists` takes one argument (reported at the closing parenthesis).
package main

main :: proc() {
	x := #exists()
	_ = x
}
