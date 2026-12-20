// expect-error: type-mismatch
// M7 array programming: a typed scalar of another type.
package main

Dir :: enum { N, E }
Flag :: enum { A, B }

main :: proc() {
	a: [2]int
	f: f32
	_ = a * f
}
