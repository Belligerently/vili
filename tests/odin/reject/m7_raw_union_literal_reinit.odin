// expect-error: redeclared
// M7: one field of a `using` #raw_union per struct literal (upstream wording and position).
package main

import "core:fmt"

S :: struct {
	using _: struct #raw_union {
		a: u32,
		b: u8,
		using _: bit_field u32 {
			lo: u8 | 4,
			hi: u16 | 12,
		},
	},
	k: int,
}

T :: struct {
	x: u8,
	using u: struct #raw_union {
		f: f32,
		i: u32,
	},
}

main :: proc() {
	v := u32(0x11223344)
	w := u8(0xEE)
	s1 := S{a = v, b = w, k = 1}
	s3 := S{a = v, lo = 3}
	s6 := S{hi = 0xABC}
	fmt.println(transmute([16]u8)s3)
	fmt.println(transmute([16]u8)s6)
	t1 := T{x = 1, f = 1.5}
	t2 := T{i = 7, x = 2}
	fmt.println(t1.i, t2.f == 0, t2.i, t2.x)
}
