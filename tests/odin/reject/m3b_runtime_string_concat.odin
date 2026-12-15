// expect-error: invalid-op
package main

main :: proc() {
	a := "x"
	b := a + "y"
	_ = b
}
