// M7: `bit_field` types (37 standard library packages were refused for them). Field reads
// (masked or sign-extended), writes, compound assignment, through pointers, in arrays and
// structs, `using` bit_field fields of a struct (core:sys/darwin), integer, enum and bool
// fields, single-integer, 128-bit and byte-array backings, literals (constant, global),
// equality, conversion to and from the backing type, the bit_field intrinsics, and
// printing through type info, numeric conversions.
package main

import "core:fmt"
import "base:intrinsics"

Kind :: enum u8 { A, B, C, D }

Header :: bit_field u32 {
	version: u8   | 3,
	kind:    Kind | 2,
	flag:    bool | 1,
	delta:   i16  | 10,
	rest:    u32  | 16,
}

Wide :: bit_field [3]u8 {
	a: u8  | 4,
	b: u16 | 12,
	c: i8  | 8,
}

Small :: bit_field u8 {
	lo: u8 | 4,
	hi: u8 | 4,
}

Port :: struct {
	name: u32,
	_: u32,
	using _: bit_field u32 {
		_:           u32 | 16,
		disposition: u32 | 8,
		type:        u32 | 8,
	},
}

Enc :: bit_field u16 {
	lo: u8 | 4,
	mid: i8 | 8,
	hi: u8 | 4,
}

Big :: bit_field u128 {
	a: u64 | 60,
	b: u64 | 64,
	c: i8 | 4,
}

Holder :: struct {
	tag: u8,
	e:   Enc,
	n:   i32,
}

CONST_H :: Header{version = 5, kind = .C, flag = true, delta = -3, rest = 0xBEEF}
global_small := Small{lo = 7, hi = 9}
global_holder := Holder{tag = 2, e = Enc{lo = 1, mid = -5, hi = 15}, n = 4}

take :: proc(e: Enc) -> int { return int(e.mid) + int(e.hi) }
give :: proc(x: u8) -> Enc { return Enc{lo = x, mid = -1, hi = x + 1} }

basics :: proc() {
	h: Header
	h.version = 6
	h.kind = .D
	h.flag = true
	h.delta = -200
	h.rest = 0x1234
	fmt.println(h.version, h.kind, h.flag, h.delta, h.rest)
	fmt.println(h)
	fmt.println(transmute(u32)h, size_of(Header), align_of(Header))
	h.delta += 5
	h.version -= 1
	fmt.println(h.delta, h.version)
	w := Wide{a = 0xF, b = 0xABC, c = -1}
	fmt.println(w, w.a, w.b, w.c, transmute([3]u8)w, size_of(Wide), align_of(Wide))
	w.b = 0x123
	fmt.println(transmute([3]u8)w)
	s := Small{lo = 1, hi = 2}
	t := Small{hi = 2, lo = 1}
	fmt.println(s == t, s != Small{}, s)
	c := CONST_H
	fmt.println(c, c.delta)
	p := &h
	p.version = 2
	fmt.println(p.version, p^)
	arr: [2]Small
	arr[1].hi = 15
	fmt.println(arr)
	fmt.printf("%v %#v\n", s, s)
	x: Header = {}
	fmt.println(x)
}

more :: proc() {
	p: Port
	p.disposition = 0x11
	p.type = 0xFE
	p.name = 7
	fmt.println(p.disposition, p.type, p.name, transmute([3]u32)p)
	pp := &p
	pp.type -= 0x10
	fmt.println(pp.type, p)

	fmt.println(intrinsics.type_is_bit_field(Enc), intrinsics.type_is_bit_field(u16))
	fmt.println(intrinsics.type_field_bit_offset(Enc, "mid"), intrinsics.type_field_bit_size(Enc, "hi"))

	e := Enc{lo = 3, mid = -100, hi = 9}
	u := u16(e)
	e2 := Enc(u ~ 0xF000)
	fmt.println(u, e2, transmute(u16)e2, size_of(Enc), align_of(Enc))

	b: Big
	b.a = 0x0FFF_FFFF_FFFF_FFFF
	b.b = 0xDEAD_BEEF_CAFE_F00D
	b.c = -3
	fmt.println(b.a, b.b, b.c, transmute(u128)b)
	b.b += 1
	fmt.println(b)

	h := Holder{tag = 1, e = give(5), n = -9}
	fmt.println(h, take(h.e))
	h.e.mid *= 2
	fmt.printf("%v %x\n", h.e, transmute(u16)h.e)
	arr := [2]Enc{give(1), give(2)}
	for &x in arr { x.lo += 10 }
	fmt.println(arr)
	fmt.println(global_small, global_holder, global_holder.e.mid)
	global_small.hi = 3
	fmt.println(global_small)
	casts()
}

// An integer-backed bit_field converts like its backing integer, to and from any integer
// or float type (upstream `core_type`).
casts :: proc() {
	Signed :: bit_field u8 {
		lo: u8 | 4,
		hi: i8 | 4,
	}
	s := Signed{lo = 3, hi = -1}
	v := u16(0x1234)
	f := 300.7
	n := i8(-2)
	fmt.println(u16(s), i64(s), f32(s), int(s), Signed(v), Signed(f), uint(Signed(v)), i8(s), Signed(n))
	fmt.println(Small(5), Small(0x7F), Small(f64(3)), u8(Small(9)))
	b := Big{a = 1, b = 2, c = -1}
	fmt.println(u128(b), i32(b), Big(u64(1) << 63))
}

main :: proc() {
	basics()
	more()
}
