// M7 (core:net `return res.?`, reached through core:flags): `.?` on a union with several
// variants names the variant through the first target's type, in a return with two
// results and in a two-value assignment (upstream `check_unpack_arguments`).
package main

import "core:fmt"

Value :: union { int, string, f64 }

as_int :: proc(v: Value) -> (int, bool) {
	return v.?
}

as_string :: proc(v: Value) -> (s: string, ok: bool) {
	return v.?
}

main :: proc() {
	fmt.println(as_int(3), as_int("x"))
	fmt.println(as_string("hi"), as_string(1.5))
	v: Value = "str"
	s: string
	ok: bool
	s, ok = v.?
	fmt.println(s, ok)
}
