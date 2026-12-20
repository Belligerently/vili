// M7.5 (found while re-checking the known-limitations list): reading a union element of a
// constant aggregate (`CS[0].u`, `UA[1]`) was an internal compiler error ("Union is not a
// scalar type"; alpha.2 handled it). The checker attached the element's constant value to
// an operand of the union type; such elements are now read from the constant's data.
package main

import "core:fmt"

U :: union {
	int,
	f32,
	string,
}

S :: struct {
	n: int,
	u: U,
}

E :: enum {
	A,
	B,
}

CS :: [2]S{{1, 10}, {u = f32(2.5)}}
UA :: [3]U{1, f32(2.5), "three"}
EA :: [E]U {
	.A = 7,
	.B = "bee",
}
NESTED :: [2][2]U{{1, 2}, {"x", f32(0.5)}}

describe :: proc(u: U) -> string {
	switch v in u {
	case int:
		return fmt.tprint("int", v)
	case f32:
		return fmt.tprint("f32", v)
	case string:
		return fmt.tprint("string", v)
	}
	return "nil"
}

main :: proc() {
	fmt.println(CS[0].n, CS[0].u, CS[1].u)
	fmt.println(UA[0], UA[1], UA[2])
	fmt.println(EA[.A], EA[.B])
	fmt.println(NESTED[0][1], NESTED[1][0], NESTED[1][1])
	fmt.println(describe(CS[0].u), describe(UA[2]), describe(EA[.B]))
	u := UA[1]
	f, ok := u.(f32)
	fmt.println(f, ok)
}
