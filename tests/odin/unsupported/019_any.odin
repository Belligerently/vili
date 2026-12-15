// expect-unsupported
// Uses the any type (needs type info, M4).
package main

main :: proc() {
	x: any = 5
	_ = x
}
