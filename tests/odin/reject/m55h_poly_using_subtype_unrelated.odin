// expect-error: type-mismatch
// M5.5 hardening: a struct that is not a 'using' subtype does not satisfy the
// specialization, even with the same fields (Vili accepted it: a missing diagnostic).
package main
Node  :: struct { id: int }
Other :: struct { id: int }
ptr_of :: proc(node: $T/^Node) -> int { return 0 }
main :: proc() {
	o: Other
	_ = ptr_of(&o)
}
