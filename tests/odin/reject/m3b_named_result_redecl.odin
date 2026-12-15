// expect-error: redeclared
package main

f :: proc(a: int) -> (a: int) {
	return
}

main :: proc() {
	_ = f(1)
}
