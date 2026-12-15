// expect-error: invalid-op
package main

main :: proc() {
	x := 3
	_ = len(x)
}
