// M7 (core:crypto/_fiat field_p256r1, found by the stdlib survey): `---` among several
// initializers of one declaration, for aggregate and scalar types (an internal error before).
package main

import "core:fmt"

Elem :: distinct [4]u64

f :: proc(arg1: ^Elem) {
	t0, t1, xx: Elem = ---, ---, arg1^
	t0 = xx
	t1 = t0
	fmt.println(t0, t1, xx)
}

main :: proc() {
	e := Elem{1, 2, 3, 4}
	f(&e)
	g()
}

g :: proc() {
	a, b, c, d: int = 1, ---, 3, ---
	fmt.println(a, c)
	_, y, z: [2]f32 = {1, 1}, ---, {2, 2}
	fmt.println(z)
}
