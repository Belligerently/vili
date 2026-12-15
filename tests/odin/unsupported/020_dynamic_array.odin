// expect-unsupported
// Uses a dynamic array (needs the runtime, M4).
package main

main :: proc() {
	d: [dynamic]int
	_ = d
}
