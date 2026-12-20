package main

import "core:fmt"
import "core:math"
import "base:intrinsics"

// M7.5: the simd_* intrinsics added in M7.5, compared with the official compiler.

f4 :: #simd[4]f32
d2 :: #simd[2]f64
d4 :: #simd[4]f64
i4 :: #simd[4]i32
u4 :: #simd[4]u32
b16 :: #simd[16]u8
s16 :: #simd[16]i8
h8 :: #simd[8]i16
uh8 :: #simd[8]u16
u8x8 :: #simd[8]u8
l2 :: #simd[2]i64
ul2 :: #simd[2]u64
bb4 :: #simd[4]bool
i8x4 :: #simd[4]i8
u8x32 :: #simd[32]u8

main :: proc() {
	nan := math.nan_f32()
	inf := math.inf_f32(1)
	a := f4{1.5, -2.5, 2.5, -0.5}
	b := f4{nan, inf, -inf, -0.0}
	x := i4{max(i32), min(i32), -7, 9}
	y := i4{1, -1, 3, -9}

	// Saturating arithmetic: all lane widths, signed and unsigned.
	fmt.println(intrinsics.simd_saturating_add(x, y), intrinsics.simd_saturating_sub(x, y))
	fmt.println(intrinsics.simd_saturating_add(x, x), intrinsics.simd_saturating_sub(y, x))
	ux := transmute(u4)x
	uy := transmute(u4)y
	fmt.println(intrinsics.simd_saturating_add(ux, uy), intrinsics.simd_saturating_sub(ux, uy), intrinsics.simd_saturating_sub(uy, ux))
	p := b16{0, 1, 2, 3, 250, 251, 252, 253, 254, 255, 128, 127, 9, 8, 7, 6}
	q := b16{255, 255, 3, 3, 10, 10, 10, 10, 1, 1, 128, 128, 0, 0, 200, 200}
	fmt.println(intrinsics.simd_saturating_add(p, q), intrinsics.simd_saturating_sub(p, q))
	sp := transmute(s16)p
	sq := transmute(s16)q
	fmt.println(intrinsics.simd_saturating_add(sp, sq), intrinsics.simd_saturating_sub(sp, sq))
	h := h8{32000, -32000, 300, -32768, 32767, 5, 6, 7}
	k := h8{1000, -1000, 300, 1, 1, -5, 0, 100}
	fmt.println(intrinsics.simd_saturating_add(h, k), intrinsics.simd_saturating_sub(h, k), intrinsics.simd_saturating_sub(transmute(uh8)k, transmute(uh8)h))
	l := l2{max(i64) - 1, min(i64) + 3}
	m := l2{5, -7}
	fmt.println(intrinsics.simd_saturating_add(l, m), intrinsics.simd_saturating_sub(l, m), intrinsics.simd_saturating_add(transmute(ul2)l, transmute(ul2)m))

	// Pairwise, reductions.
	fmt.println(intrinsics.simd_pairwise_add(a, f4{10, 20, 30, 40}), intrinsics.simd_pairwise_sub(x, y), intrinsics.simd_pairwise_add(p, q))
	big := f4{1e20, 1, -1e20, 1}
	fmt.println(intrinsics.simd_reduce_add_bisect(big), intrinsics.simd_reduce_add_pairs(big), intrinsics.simd_reduce_add_ordered(big))
	fmt.println(intrinsics.simd_reduce_mul_bisect(a), intrinsics.simd_reduce_mul_pairs(a), intrinsics.simd_reduce_mul_ordered(a))
	nz := f4{-0.0, -0.0, -0.0, -0.0}
	fmt.println(intrinsics.simd_reduce_add_ordered(nz), intrinsics.simd_reduce_add_bisect(nz), intrinsics.simd_reduce_add_pairs(nz))
	fmt.println(intrinsics.simd_reduce_add_bisect(x), intrinsics.simd_reduce_mul_pairs(y), intrinsics.simd_reduce_add_ordered(p), intrinsics.simd_reduce_mul_ordered(h))
	dd := d4{0.1, 0.2, 0.3, 1e16}
	fmt.println(intrinsics.simd_reduce_add_bisect(dd), intrinsics.simd_reduce_add_pairs(dd), intrinsics.simd_reduce_add_ordered(dd))
	fmt.println(intrinsics.simd_reduce_any(y), intrinsics.simd_reduce_all(y), intrinsics.simd_reduce_all(i4{1, 2, 4, 8}), intrinsics.simd_reduce_all(i4{3, 7, 5, 1}))
	fmt.println(intrinsics.simd_reduce_any(bb4{false, false, true, false}), intrinsics.simd_reduce_all(bb4{true, true, true, false}), intrinsics.simd_reduce_all(bb4{true, true, true, true}))
	if intrinsics.simd_reduce_any(i4{}) { fmt.println("any of zeros") } else { fmt.println("none") }
	ok: bool = intrinsics.simd_reduce_all(p)
	fmt.println(ok)

	// Lane movement.
	fmt.println(intrinsics.simd_odd_even(x, y), intrinsics.simd_lanes_reverse(p), intrinsics.simd_lanes_reverse(a))
	fmt.println(intrinsics.simd_lanes_rotate_left(x, 1), intrinsics.simd_lanes_rotate_right(x, 1), intrinsics.simd_lanes_rotate_left(p, -3), intrinsics.simd_lanes_rotate_right(p, 19))
	fmt.println(intrinsics.simd_lanes_shift_left(x, 1), intrinsics.simd_lanes_shift_right(x, 3), intrinsics.simd_lanes_shift_left(x, 4), intrinsics.simd_lanes_shift_right(p, 0), intrinsics.simd_lanes_shift_left(p, 100))
	fmt.println(intrinsics.simd_interleave(x, y), intrinsics.simd_interleave(i8x4{1, 2, 3, 4}, i8x4{5, 6, 7, 8}, i8x4{9, 10, 11, 12}, i8x4{13, 14, 15, 16}), intrinsics.simd_interleave(a))
	e0, e1 := intrinsics.simd_deinterleave(p, 2)
	fmt.println(e0, e1)
	g0, g1, g2, g3 := intrinsics.simd_deinterleave(p, 4)
	fmt.println(g0, g1, g2, g3, intrinsics.simd_deinterleave(x, 1))
	fmt.println(intrinsics.simd_to_bits(a), intrinsics.simd_to_bits_signed(b), intrinsics.simd_to_bits(x), intrinsics.simd_to_bits_signed(ux), intrinsics.simd_to_bits(d2{-1, 0.5}))

	// Runtime swizzles: tbl for byte lanes (out-of-range is 0), masked indices otherwise.
	idx := b16{15, 0, 1, 16, 200, 3, 3, 3, 7, 8, 9, 10, 255, 31, 2, 1}
	fmt.println(intrinsics.simd_runtime_swizzle(p, idx))
	fmt.println(intrinsics.simd_runtime_swizzle(x, i4{3, 2, 5, -1}), intrinsics.simd_runtime_swizzle(u8x8{1, 2, 3, 4, 5, 6, 7, 8}, u8x8{7, 9, 0, 100, 1, 1, 1, 15}))
	w: u8x32
	for i in 0..<32 { w = intrinsics.simd_replace(w, i, u8(i * 3)) }
	wi: u8x32
	for i in 0..<32 { wi = intrinsics.simd_replace(wi, i, u8((i * 7 + 5) % 40)) }
	fmt.println(intrinsics.simd_runtime_swizzle(w, wi))

	// Sums of n.
	fmt.println(intrinsics.simd_sums_of_n(p, 2), intrinsics.simd_sums_of_n(p, 4), intrinsics.simd_sums_of_n(p, 16), intrinsics.simd_sums_of_n(a, 4), intrinsics.simd_sums_of_n(nz, 2), intrinsics.simd_sums_of_n(nz, 4))

	// Rounding and reciprocals.
	r := f4{2.5, -2.5, 0.49999997, -1.5}
	fmt.println(intrinsics.simd_ceil(r), intrinsics.simd_floor(r), intrinsics.simd_trunc(r), intrinsics.simd_nearest(r))
	fmt.println(intrinsics.simd_ceil(b), intrinsics.simd_nearest(f4{0.5, 1.5, 3.5, -0.5}))
	rd := d2{-3.5, 4.5}
	fmt.println(intrinsics.simd_ceil(rd), intrinsics.simd_floor(rd), intrinsics.simd_trunc(rd), intrinsics.simd_nearest(rd))
	fmt.println(intrinsics.simd_approx_recip(f4{2, -4, 0, 3}), intrinsics.simd_approx_recip_sqrt(f4{4, 16, 2, 0}))
	fmt.println(intrinsics.simd_approx_recip(d2{8, -0.0}), intrinsics.simd_approx_recip_sqrt(d2{4, 2}), intrinsics.simd_approx_recip_sqrt(d2{1e10, 0.01}))

	// Clamp.
	fmt.println(intrinsics.simd_clamp(x, i4{-5, -5, -5, -5}, i4{5, 5, 5, 5}), intrinsics.simd_clamp(b, f4{-1, -1, -1, -1}, f4{1, 1, 1, 1}), intrinsics.simd_clamp(p, q, b16(200)))

	// Masked memory.
	mem := [8]i32{10, 20, 30, 40, 50, 60, 70, 80}
	mask := i4{1, 0, 3, 2}
	fmt.println(intrinsics.simd_masked_load(&mem[2], y, mask), intrinsics.simd_masked_expand_load(&mem[1], y, mask), intrinsics.simd_masked_load(rawptr(&mem[0]), y, bb4{true, true, false, true}))
	intrinsics.simd_masked_store(&mem[0], x, mask)
	fmt.println(mem)
	intrinsics.simd_masked_compress_store(&mem[4], y, i4{0, 1, 0, 1})
	fmt.println(mem)
	ptrs := #simd[4]rawptr{&mem[7], nil, &mem[1], &mem[1]}
	fmt.println(intrinsics.simd_gather(ptrs, y, bb4{true, false, true, true}))
	intrinsics.simd_scatter(ptrs, x, bb4{true, false, true, true})
	fmt.println(mem)
}
