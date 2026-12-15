// expect-error: not-assignable
package main

f :: proc(x: int) -> ^int {
	return &x
}

main :: proc() {
	_ = f(1)
}
