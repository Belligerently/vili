// expect-error: invalid-op
// M7 array programming: '&~' needs integer or bit_set elements.
package main

Dir :: enum { N, E }
Flag :: enum { A, B }

main :: proc() {
	a: [2]bool
	_ = a &~ a
}
