package main
import "base:intrinsics"
foreign import libc "system:System"
foreign libc { printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 --- }

u32x4 :: #simd[4]u32
ROT :: u32x4{16, 16, 16, 16}
BIG :: u32x4{40, 3, 31, 32}

pr :: proc(v: u32x4) {
	printf("%u %u %u %u\n", intrinsics.simd_extract(v, 0), intrinsics.simd_extract(v, 1), intrinsics.simd_extract(v, 2), intrinsics.simd_extract(v, 3))
}

qr :: proc(a, b: u32x4) -> (u32x4, u32x4) {
	a, b := a, b
	a = intrinsics.simd_add(a, b)
	b = intrinsics.simd_bit_xor(intrinsics.simd_shl(b, ROT), intrinsics.simd_shr(b, ROT))
	return a, b
}

main :: proc() {
	a := u32x4{1, 2, 0xffff_fff0, 4}
	b := u32x4{0x12345678, 7, 0x20, 9}
	x, y := qr(a, b)
	pr(x); pr(y)
	pr(intrinsics.simd_shl(b, BIG))
	pr(intrinsics.simd_shr_masked(b, BIG))
	pr(intrinsics.simd_lanes_eq(a, u32x4{1, 0, 0xffff_fff0, 0}))
	pr(intrinsics.simd_min(a, b))
	pr(intrinsics.simd_select(u32x4{0, 1, 0, 5}, a, b))
	pr(intrinsics.simd_indices(u32x4))
	pr(intrinsics.simd_replace(a, 2, 77))
	printf("%u %u %u\n", intrinsics.simd_reduce_or(b), intrinsics.simd_reduce_min(a), intrinsics.simd_reduce_max(b))
	s: [32]u8
	s[3] = 0x80; s[17] = 0xff
	v := intrinsics.unaligned_load(cast(^#simd[32]u8)&s[0])
	m := intrinsics.simd_extract_msbs(v)
	printf("%d %d %d %d\n", i32(3 in m), i32(17 in m), i32(4 in m), i32(card(m)))
	z: #simd[16]u8
	ne := intrinsics.simd_lanes_ne(z, intrinsics.unaligned_load(cast(^#simd[16]u8)&s[8]))
	printf("%u\n", u32(intrinsics.simd_reduce_or(ne)))
	f := #simd[4]f32{1.5, -2, 3, -0.0}
	g := intrinsics.simd_abs(intrinsics.simd_mul(f, #simd[4]f32{2, 2, 2, 2}))
	printf("%f %f %f %f\n", f64(intrinsics.simd_extract(g, 0)), f64(intrinsics.simd_extract(g, 1)), f64(intrinsics.simd_reduce_max(g)), f64(intrinsics.simd_reduce_min(f)))
}
