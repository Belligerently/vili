// expect-error: invalid-op
// Mutually recursive by-value types (through an array); reported at the first declared type.
package main

A :: struct { b: B }
B :: struct { a: [2]A }

main :: proc() {
	x: A
	_ = x
}
