// expect-unsupported
// A bit_set backed by an array of big-endian integers (M7.5): bits would be numbered
// differently from the little-endian word-at-a-time lowering, so Vili refuses it.
package main

E :: enum { A, B, C }

main :: proc() {
	s: bit_set[E; [2]u64be]
	s += {.B}
	_ = s
}
