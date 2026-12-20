// M7.5: simd_shl/shr (masked and unmasked) and simd_saturating_add/sub on 16-byte vectors
// are single NEON instructions (ushl/sshl with the out-of-range rules built around them,
// sqadd/uqadd/sqsub/uqsub); broadcasts into 16-byte vectors are one dup. Every lane width,
// signed and unsigned, amounts in and out of range, values at the limits.
package main

import "base:intrinsics"
import "core:fmt"

H: u64 = 1469598103934665603

mix :: proc(v: $T) {
	b := transmute([size_of(T)]u8)v
	for x in b {
		H = (H ~ u64(x)) * 1099511628211
	}
}

shifts :: proc($S: typeid, $U: typeid, vals: [$N]S, amts: [N]U) {
	x := transmute(#simd[N]S)vals
	y := transmute(#simd[N]U)amts
	mix(intrinsics.simd_shl(x, y))
	mix(intrinsics.simd_shr(x, y))
	mix(intrinsics.simd_shl_masked(x, y))
	mix(intrinsics.simd_shr_masked(x, y))
	ux := transmute(#simd[N]U)vals
	mix(intrinsics.simd_shl(ux, y))
	mix(intrinsics.simd_shr(ux, y))
	mix(intrinsics.simd_shr_masked(ux, y))
	mix(intrinsics.simd_saturating_add(x, transmute(#simd[N]S)amts))
	mix(intrinsics.simd_saturating_sub(x, transmute(#simd[N]S)amts))
	mix(intrinsics.simd_saturating_add(ux, y))
	mix(intrinsics.simd_saturating_sub(ux, y))
	bc: #simd[N]S = S(-3)
	mix(bc)
}

main :: proc() {
	shifts(i8, u8, [16]i8{-128, 127, -1, 1, 0, 64, -64, 5, -5, 100, -100, 3, 2, 1, -2, 77}, [16]u8{0, 1, 7, 8, 9, 200, 255, 128, 127, 3, 6, 4, 15, 16, 2, 1})
	shifts(i16, u16, [8]i16{-32768, 32767, -1, 1, 1000, -1000, 12345, -7}, [8]u16{0, 15, 16, 17, 255, 256, 65535, 3})
	shifts(i32, u32, [4]i32{min(i32), max(i32), -1, 123456}, [4]u32{31, 32, 33, 0xffff_ff01})
	shifts(i32, u32, [4]i32{-5, 5, 1, -1}, [4]u32{1, 2, 0x100, 30})
	shifts(i64, u64, [2]i64{min(i64), -12345}, [2]u64{63, 64})
	shifts(i64, u64, [2]i64{max(i64), 1}, [2]u64{1, 0x8000_0000_0000_0001})
	a := #simd[4]f32{1, 2, 3, 4}
	b := a * (#simd[4]f32)(0.5)
	fmt.println(b, H)
}
