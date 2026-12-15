// expect-error: invalid-op
// A negative array count.
package main

main :: proc() {
	x: [-1]int
	_ = x
}
