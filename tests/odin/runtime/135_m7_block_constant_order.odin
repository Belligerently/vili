// M7 (odin-http cookie.odin): a block's constant, type and procedure declarations are order-independent (upstream check_scope_decls); a nested procedure's signature names a type declared later in the block, constants name later constants, and an inner block's procedure is used before its declaration.
package main

import "core:fmt"

outer :: proc(v: int) -> (int, bool) {
	make_pair :: proc(a: int) -> (p: Pair, ok: bool) {
		if a < 0 { return }
		return Pair{a, a * SCALE}, true
	}
	r, ok := make_pair(v)
	Pair :: struct { a, b: int }
	SCALE :: BASE + 1
	BASE :: 9
	return r.a + r.b, ok
}

main :: proc() {
	f :: proc() -> T { return T{x = K} }
	fmt.println(f(), g(2))
	T :: struct { x: int }
	K :: 5 + J
	J :: 1
	g :: proc(a: int) -> int { return a * K }
	if true {
		fmt.println(h())
		h :: proc() -> int { return 9 }
	}
	fmt.println(outer(4))
	fmt.println(outer(-1))
}
