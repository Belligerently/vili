// expect-error: type-mismatch
// M7 array programming: no scalar broadcast to an enumerated array.
package main

Dir :: enum { N, E }
Flag :: enum { A, B }

main :: proc() {
	e: [Dir]int
	_ = e * 10
}
