// expect-error: redeclared
// M7.5 (MR-12 follow-up): a member of a `using` bit_field collides with a field promoted
// from a deeper `using` struct. Vili accepted the struct and gave the deeper field
// precedence; upstream rejects it at the first declaration of the name.
package main

import "core:fmt"

Deep :: struct { x: int }
Mid :: struct { using deep: Deep }

S :: struct {
	using mid: Mid,
	using bf:  bit_field u32 {
		x: u32 | 8,
	},
}

main :: proc() {
	s: S
	fmt.println(s.bf.x)
}
