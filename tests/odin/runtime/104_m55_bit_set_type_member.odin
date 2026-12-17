// M5.5 (found by --check-all in core:sys/darwin): `Set.Member` names a member of a
// bit_set's enum element type.
package main

import "core:fmt"

E :: enum u8 { A, B, C }
S :: bit_set[E; u16]

main :: proc() {
	m := S{.B}
	x := S.B
	fmt.println(S.A in m, S.B in m, x, type_of(x) == E, u32(S.C in m) * 4)
}
