// expect-error: invalid-op
// M7 array programming: '*' on bit_set elements.
package main

Dir :: enum { N, E }
Flag :: enum { A, B }

main :: proc() {
	a: [2]bit_set[Flag]
	_ = a * a
}
