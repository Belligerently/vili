// M7.5: an untyped constant shift amount of simd_shl/simd_shr becomes a vector of unsigned
// lanes of the operand's width, also for signed lanes (core:image/jpeg; was refused).
package main

import "base:intrinsics"
import "core:fmt"

main :: proc() {
	v := #simd[8]i32{-100000, -3, 0, 7, 65536, 1 << 20, -(1 << 20), 123456789}
	fmt.println(intrinsics.simd_shr(v, 16), intrinsics.simd_shl(v, 3))
	k: u32 = 2
	fmt.println(intrinsics.simd_shr_masked(v, 33))
	w := #simd[4]u8{200, 1, 2, 3}
	fmt.println(intrinsics.simd_shr(w, 1), intrinsics.simd_shl(w, #simd[4]u8{1, 2, 3, 9}))
}
