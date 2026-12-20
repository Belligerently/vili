// expect-error: redeclared
// M7.5 (MR-12 follow-up): a field declared after a `using` field that already promoted the
// same name. Upstream reports the later field; Vili accepted the struct.
package main

import "core:fmt"

A :: struct { x: int }

S :: struct {
	using a: A,
	x: f32,
}

main :: proc() {
	s: S
	fmt.println(s.a.x)
}
