// expect-error: invalid-op
// M7 array programming: '-' needs numeric elements.
package main

Dir :: enum { N, E }
Flag :: enum { A, B }

main :: proc() {
	a: [2]bool
	_ = -a
}
