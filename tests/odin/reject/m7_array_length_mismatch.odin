// expect-error: type-mismatch
// M7 array programming: arrays of different lengths.
package main

Dir :: enum { N, E }
Flag :: enum { A, B }

main :: proc() {
	a: [2]int
	b: [3]int
	_ = a + b
}
