// expect-error: arg-count
package main

two :: proc() -> (int, int) { return 1, 2 }

main :: proc() {
	a, b, c := two()
	_, _, _ = a, b, c
}
