// expect-error: invalid-op
// M7.5: diagnostic of the simd_* intrinsics added in M7.5 (upstream check_builtin_simd_operation).
package main

import "base:intrinsics"

main :: proc() {
	v := #simd[4]i32{1, 2, 3, 4}
	_ = intrinsics.simd_lanes_shift_left(v, -1)
}
