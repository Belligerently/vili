// expect-error: type-mismatch
// M7: intrinsics.type_field_type of a field the type does not have (inside size_of, so upstream reports only the field).
package main

import "base:intrinsics"

S :: struct { a: int }

main :: proc() {
	b := size_of(intrinsics.type_field_type(S, "b"))
	_ = b
}
