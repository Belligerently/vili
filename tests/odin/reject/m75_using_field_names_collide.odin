// expect-error: redeclared
// M7.5 (MR-12 follow-up): the names a `using` field promotes join the struct's scope
// (upstream `populate_using_entity_scope`), so two `using` fields that both bring an `x`
// are an error, reported where the first `x` is declared. Vili accepted the struct.
package main

import "core:fmt"

A :: struct { x: int }
B :: struct { y: int, x: f32 }

S :: struct {
	using a: A,
	using b: B,
}

main :: proc() {
	s: S
	fmt.println(s.a.x)
}
