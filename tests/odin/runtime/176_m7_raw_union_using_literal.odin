// M7 (core:rexcode/isa/arm32 and arm64 `Operand`): struct literals naming fields reached
// through a `using` `#raw_union` field, including a `using` bit_field inside it. Vili refused
// these as unsupported since M5.5. They follow upstream: one field of each such raw union per
// literal (see reject/m7_raw_union_literal_*), stored in element order.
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
	more()
	v := u32(0x11223344)
	w := u8(0xEE)
	s3 := S{a = v, lo = 3}
	s6 := S{hi = 0xABC}
	fmt.println(transmute([16]u8)s3)
	fmt.println(transmute([16]u8)s6)
	t1 := T{x = 1, f = 1.5}
	t2 := T{i = 7, x = 2}
	fmt.println(t1.i, t2.f == 0, t2.i, t2.x)
}

more :: proc() {
	v := u32(0x11223344)
	s := S{k = 5, a = v}
	r := S{b = 0x7F, k = -1}
	q := S{a = v, lo = 3, k = 9}
	fmt.println(transmute([16]u8)s, transmute([16]u8)r, transmute([16]u8)q, q.hi, q.lo)
}
