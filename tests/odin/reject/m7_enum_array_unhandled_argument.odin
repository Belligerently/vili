// expect-error: invalid-op
// M7 accepted-invalid (R-78): enumerated array literals must set every case unless #partial.
package main

E :: enum { A, B, C }

main :: proc() {
	f :: proc(a: [E]int) {}
	f({.A = 1})
	y := #partial [E]int{.A = 1}
	_ = y
}
