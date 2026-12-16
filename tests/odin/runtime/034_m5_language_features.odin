package main

// M5 regressions: language features added for the core:fmt hello world. Default import
// name (last path element), ranged compound literals, bit_set iteration, named arguments
// to procedure groups, `.?`, `any{}`, `#unroll`, nested polymorphic procedures, iterator
// `for`, implicit selectors through unions, enum casts, block constants, procedure values
// as union variants, `#simd` broadcast and `copy` from a string.

import "base:runtime"
import "base:intrinsics"
import "core:math/bits"

p :: proc(i: int) { runtime.print_int(i); runtime.print_string(" ") }
nl :: proc() { runtime.print_string("\n") }

Flag :: enum { A, B, C, D }
Mode :: enum u8 { Off, On }
Kind :: union { Mode, int }
Only :: union { int }

area_i :: proc(w: int, h: int = 2) -> int { return w * h }
area_f :: proc(w: f64, scale: f64) -> int { return int(w * scale) }
area :: proc { area_i, area_f }

Counter :: struct { n, limit: int }
next :: proc(c: ^Counter) -> (int, int, bool) {
	if c.n >= c.limit { return 0, 0, false }
	c.n += 1
	return c.n * 10, c.n, true
}

Callback :: proc(x: int) -> int
Handler :: union { Callback, string }
twice :: proc(x: int) -> int { return 2 * x }

outer :: proc(x: int) -> int {
	// A named polymorphic procedure nested in a procedure body.
	sq :: proc(v: $T) -> T { return v * v }
	return sq(x) + int(sq(f64(1.5)) * 4)
}

main :: proc() {
	// Default import name `bits` (package `math_bits`).
	p(int(bits.count_ones(u32(0xF0F0)))); p(int(bits.reverse_bits(u8(1)))); nl()

	// Ranged compound literals.
	r := [8]int{0 ..< 3 = 7, 5 ..= 6 = 2, 7 = 9}
	for v in r { p(v) }
	nl()

	// bit_set iteration.
	fs := bit_set[Flag]{.A, .C, .D}
	for f in fs { p(int(f)) }
	nl()

	// Named arguments selecting a procedure group member, with a default.
	p(area(w = 3)); p(area(w = 2.5, scale = 4)); nl()

	// `.?` on a union, `any{}`.
	o: Only = 5
	if v, ok := o.?; ok { p(v) }
	k: Kind = 7
	n, isint := k.(int)
	p(n); p(int(isint))
	a := any{}
	p(int(a.data == nil)); nl()

	// `#unroll for`.
	s := 0
	#unroll for i in 0 ..< 4 { s += i * i }
	p(s); nl()

	// Nested polymorphic procedure.
	p(outer(5)); nl()

	// Iterator `for`.
	c := Counter{limit = 3}
	for v, i in next(&c) { p(v + i) }
	nl()

	// Implicit selector through a union with one enum variant.
	k = .On
	if m, ok := k.(Mode); ok { p(int(m)) }
	// Enum casts: enum <-> enum, float -> enum, enum -> boolean.
	p(int(Flag(Mode.On))); p(int(Flag(f64(2)))); fb := Flag.B
	p(int(b8(fb))); nl()

	// A block's constants are known before its other statements.
	{
		x := LATER * 2
		LATER :: 21
		p(x)
	}
	nl()

	// A procedure value as a union variant, by its declared type.
	h: Handler = twice
	if cb, ok := h.(Callback); ok { p(cb(21)) }
	nl()

	// `#simd` broadcast of a typed constant; `copy` from a string.
	V :: #simd[4]u8
	ONES :: V(u8(0xff))
	w := ONES
	p(int(simd_lane0(V(1))) + int(simd_lane0(w)))
	buf: [5]u8
	p(copy(buf[:], "hello")); p(int(buf[4]))
	six := ([3]f32)(1.5)
	p(int(six[2] * 2)); p(int(intrinsics.simd_extract((#simd[4]i32)(7), 3))); nl()
	// reverse_bits and count_ones of integer-like values (enum, boolean, bit_set).
	p(int(intrinsics.reverse_bits(u8(1)))); p(int(intrinsics.reverse_bits(u16(3)) >> 8))
	p(int(intrinsics.reverse_bits(u32(1)) >> 28)); p(int(intrinsics.reverse_bits(u64(5)) >> 60))
	p(int(intrinsics.count_ones(Flag.D))); p(int(transmute(u8)intrinsics.count_ones(fs))); nl()
}

simd_lane0 :: proc(v: #simd[4]u8) -> u8 { return intrinsics.simd_extract(v, 0) }
