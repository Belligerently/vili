// expect-unsupported
// Uses an enumerated array [Enum]T (M3B: not supported yet).
package main

E :: enum { A, B }

main :: proc() {
	a: [E]int
	a[.A] = 1
	_ = a
}
