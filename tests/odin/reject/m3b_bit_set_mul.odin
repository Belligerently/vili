// expect-error: invalid-op
// `*` is not defined for bit_sets (upstream message).
package main

F :: enum { A, B }
S :: bit_set[F]

main :: proc() {
	a := S{.A}
	b := a * S{.B}
	_ = b
}
