// M7 (core:container/pool): offset_of_by_string(T, "field"), and offset_of's result is a typed 'uintptr' constant in both forms (upstream; Vili gave an untyped integer before M7).
package main

import "core:fmt"

Node :: struct {
	tag:  u8,
	next: ^Node,
	val:  [3]u16,
	f:    f64,
}

FIELD :: "next"

// A field promoted through `using` of an anonymous raw union and a nested struct.
Op :: struct {
	kind: u32,
	using _: struct #raw_union {
		link: ^Op,
		loop: rawptr,
	},
	using inner: struct { a: u8, b: i64 },
}

main :: proc() {
	n: Node
	fmt.println(offset_of_by_string(Node, "tag"), offset_of_by_string(Node, FIELD), offset_of_by_string(Node, "val"), offset_of_by_string(Node, "f"))
	fmt.println(offset_of(Node, val), offset_of(n.f))
	o := offset_of(Node, f)
	fmt.println(type_of(o) == uintptr, type_of(offset_of_by_string(Node, "f")) == uintptr)
	#assert(offset_of_by_string(Node, "f") == 24)
	p := uintptr(&n) + offset_of_by_string(Node, "val")
	(^[3]u16)(rawptr(p))^ = {1, 2, 3}
	fmt.println(n.val)
	fmt.println(offset_of_by_string(Op, "link"), offset_of_by_string(Op, "loop"), offset_of_by_string(Op, "b"), offset_of(Op, b))
}
