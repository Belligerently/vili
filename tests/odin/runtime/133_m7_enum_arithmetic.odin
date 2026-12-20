// M7 (odin-http status.odin): arithmetic on enum values through their base integer (upstream is_type_numeric), constant and run time, compound assignment, unary minus and bitwise operators.
package main

import "core:fmt"

Status :: enum {
	A = 1,
	B = 200,
	C = 511,
}

Small :: enum u8 { X = 3, Y = 250 }

tbl: [max(Status) + Status(1)]string

main :: proc() {
	fmt.println(len(tbl))
	s := Status.B
	t := s + .A
	fmt.println(t, int(t), int(s - .A), int(s * Status(2)), int(s / Status(3)))
	s += Status(5)
	fmt.println(int(s))
	x := Small.Y
	y := x + Small.X
	fmt.println(u8(y), int(-Status.B), u8(x & .X), u8(x | .X), u8(x ~ .X), u8(x &~ .X))
	K :: Status.C - Status.B
	fmt.println(int(K))
	s -= .A
	s *= Status(2)
	fmt.println(int(s))
	n := -s
	fmt.println(int(n))
}
