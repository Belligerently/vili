// M7.5 SIMD benchmark: five kernels over 16-byte vectors, each repeated; the checksum is
// printed so no work can be removed. The C version (simd_kernels.c) does the same work
// with Clang vector extensions.
package main

import "base:intrinsics"
import "core:fmt"

N :: 4096
REPS :: 20000
// 0: all kernels; 1..5: only that kernel (-define:KERNEL=n).
KERNEL :: #config(KERNEL, 0)

f4 :: #simd[4]f32
u16x8 :: #simd[8]u16
i4 :: #simd[4]i32

saxpy :: proc(y, x: []f4, a: f32) {
	av := f4(a)
	for i in 0 ..< len(y) {
		y[i] = y[i] + av * x[i]
	}
}

dot :: proc(x, y: []f4) -> f32 {
	acc: f4
	for i in 0 ..< len(x) {
		acc = acc + x[i] * y[i]
	}
	return intrinsics.simd_reduce_add_ordered(acc)
}

clamp_sel :: proc(v: []i4, lo, hi: i4) {
	for i in 0 ..< len(v) {
		x := intrinsics.simd_max(intrinsics.simd_min(v[i], hi), lo)
		m := intrinsics.simd_lanes_gt(x, i4(0))
		v[i] = intrinsics.simd_select(m, x, -x)
	}
}

sat :: proc(v: []u16x8, w: u16x8) {
	for i in 0 ..< len(v) {
		v[i] = intrinsics.simd_saturating_add(v[i], w)
	}
}

shifts :: proc(v: []i4) -> i32 {
	acc: i4
	for i in 0 ..< len(v) {
		acc = acc ~ intrinsics.simd_shr(v[i], #simd[4]u32{1, 2, 3, 4})
	}
	return intrinsics.simd_reduce_xor(acc)
}

main :: proc() {
	xs := make([]f4, N / 4)
	ys := make([]f4, N / 4)
	is := make([]i4, N / 4)
	us := make([]u16x8, N / 8)
	for i in 0 ..< N / 4 {
		f := f32(i % 97)
		xs[i] = {f, f + 1, f + 2, f + 3}
		ys[i] = {1, 2, 3, 4}
		is[i] = {i32(i) - 500, i32(i * 3) - 2000, i32(i) % 13, -i32(i)}
	}
	for i in 0 ..< N / 8 {
		us[i] = u16x8(u16(i * 31))
	}
	sum: f64
	ck: i64
	for r in 0 ..< REPS {
		when KERNEL == 0 || KERNEL == 1 { saxpy(ys, xs, 0.0001) }
		when KERNEL == 0 || KERNEL == 2 { sum += f64(dot(xs, ys)) }
		when KERNEL == 0 || KERNEL == 3 { clamp_sel(is, i4(-1000), i4(1000)) }
		when KERNEL == 0 || KERNEL == 4 { sat(us, u16x8(u16(r & 7))) }
		when KERNEL == 0 || KERNEL == 5 { ck += i64(shifts(is)) }
	}
	usum: u64
	for u in us {
		usum += u64(intrinsics.simd_reduce_add_ordered(u))
	}
	ysum: f64
	for y in ys {
		ysum += f64(intrinsics.simd_reduce_add_ordered(y))
	}
	isum: i64
	for v in is {
		isum += i64(intrinsics.simd_reduce_add_ordered(v))
	}
	fmt.printf("%.6e %v %v %.6e %v\n", sum, ck, usum, ysum, isum)
}
