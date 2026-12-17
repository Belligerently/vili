// M5.5: a struct field list of types without names declares fields named `_` (upstream
// `parse_field_list`; tests/internal/test_proc_group_type_inference uses `struct{int, int}`).
package main

import "core:fmt"

P :: struct{int, f32}
Q :: struct {
	^int,
	[2]u8,
	string,
}

main :: proc() {
	p := P{1, 2.5}
	fmt.println(p, size_of(P), align_of(Q), size_of(Q))
	x := 7
	q := Q{&x, {1, 2}, "q"}
	fmt.println(len(fmt.tprint(q)) > 0)
}
