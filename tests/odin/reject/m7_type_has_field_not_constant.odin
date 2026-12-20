// expect-error: type-mismatch
// M7: intrinsics.type_has_field needs a constant string.
package main

import "base:intrinsics"

S :: struct { a: int }

main :: proc() {
	s := "a"
	b := intrinsics.type_has_field(S, s)
	_ = b
}
