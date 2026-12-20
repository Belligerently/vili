package main

import "core:fmt"
import "core:math"
import "base:intrinsics"

// M7.5: 128-bit #simd operations lowered to vector instructions (NEON natively).

f4 :: #simd[4]f32
d2 :: #simd[2]f64
i4 :: #simd[4]i32
u4 :: #simd[4]u32
b16 :: #simd[16]u8
s16 :: #simd[16]i8
h8 :: #simd[8]i16
uh8 :: #simd[8]u16
l2 :: #simd[2]i64
ul2 :: #simd[2]u64

@(optimization_mode="none")
opaque :: proc(x: $T) -> T { return x }

keep :: proc(v: f4) -> f4 {
	// A vector live across a call.
	a := v * 2
	b := opaque(v)
	return a + b
}

pressure :: proc(v: i4) -> i4 {
	a := v + 1; b := v + 2; c := v + 3; d := v + 4; e := v + 5; f := v + 6; g := v + 7; h := v + 8
	i := v + 9; j := v + 10; k := v + 11; l := v + 12; m := v + 13; n := v + 14; o := v + 15; p := v + 16
	q := v + 17; r := v + 18
	return ((a * b) ~ (c * d)) + ((e - f) & (g | h)) + ((i * j) - (k * l)) + ((m &~ n) ~ (o + p)) + q * r
}

main :: proc() {
	nan := math.nan_f32()
	a := f4{1.5, -2, nan, 4}
	b := f4{0.5, 3, 1, nan}
	fmt.println(a + b, a - b, a * b, a / b)
	fmt.println(intrinsics.simd_min(a, b), intrinsics.simd_max(a, b))
	fmt.println(intrinsics.simd_lanes_eq(a, b), intrinsics.simd_lanes_ne(a, b), intrinsics.simd_lanes_lt(a, b))
	fmt.println(intrinsics.simd_lanes_le(a, b), intrinsics.simd_lanes_gt(a, b), intrinsics.simd_lanes_ge(a, b))
	fmt.println(-a, a * 2, 1 - a, intrinsics.simd_neg(b))

	c := d2{1e300, -0.0}
	e := d2{1e10, 0.0}
	fmt.println(c * e, c + e, c / e, -c, intrinsics.simd_min(c, e), intrinsics.simd_max(c, e))
	fmt.println(intrinsics.simd_lanes_eq(c, e), intrinsics.simd_lanes_ne(c, e))

	x := i4{max(i32), min(i32), -7, 9}
	y := i4{1, -1, 3, -9}
	fmt.println(x + y, x - y, x * y, x & y, x | y, x ~ y, x &~ y, ~x, -x)
	fmt.println(intrinsics.simd_min(x, y), intrinsics.simd_max(x, y), intrinsics.simd_lanes_lt(x, y), intrinsics.simd_lanes_ge(x, y))
	ux := transmute(u4)x
	uy := transmute(u4)y
	fmt.println(intrinsics.simd_min(ux, uy), intrinsics.simd_max(ux, uy), intrinsics.simd_lanes_lt(ux, uy), intrinsics.simd_lanes_gt(ux, uy))
	fmt.println(intrinsics.simd_lanes_le(ux, uy), intrinsics.simd_lanes_ge(ux, uy), intrinsics.simd_lanes_ne(x, y))

	p := b16{0, 1, 2, 3, 250, 251, 252, 253, 254, 255, 128, 127, 9, 8, 7, 6}
	q := b16{255, 255, 3, 3, 10, 10, 10, 10, 1, 1, 128, 128, 0, 0, 200, 200}
	fmt.println(p + q, p - q, p * q, intrinsics.simd_min(p, q), intrinsics.simd_max(p, q))
	sp := transmute(s16)p
	sq := transmute(s16)q
	fmt.println(intrinsics.simd_min(sp, sq), intrinsics.simd_lanes_gt(sp, sq), intrinsics.simd_lanes_gt(p, q))

	h := h8{1, -2, 300, -32768, 32767, 5, 6, 7}
	k := h8{2, 2, 300, 1, 1, -5, 0, 100}
	fmt.println(h + k, h * k, intrinsics.simd_lanes_eq(h, k), intrinsics.simd_max(h, k), intrinsics.simd_min(transmute(uh8)h, transmute(uh8)k))

	l := l2{max(i64), -5}
	m := l2{1, 7}
	fmt.println(l + m, l - m, l * m, intrinsics.simd_lanes_gt(l, m), intrinsics.simd_lanes_lt(transmute(ul2)l, transmute(ul2)m), intrinsics.simd_min(l, m))

	cond := i4{0, -1, 5, 0}
	fmt.println(intrinsics.simd_select(cond, x, y), intrinsics.simd_select(transmute(u4)cond, a, b))

	fmt.println(keep(f4{1, 2, 3, 4}), pressure(i4{1, -2, 3, -4}))

	// Broadcast operands in both positions, and assignment operators.
	z := x
	z += 3
	z *= y
	z = 100 - z
	fmt.println(z)
}
