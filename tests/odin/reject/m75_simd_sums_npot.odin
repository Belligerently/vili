// expect-error: invalid-op
// M7.5: diagnostic of the simd_* intrinsics added in M7.5 (upstream check_builtin_simd_operation).
package main

import "base:intrinsics"

main :: proc() {
	v := #simd[8]f32{1, 2, 3, 4, 5, 6, 7, 8}
	_ = intrinsics.simd_sums_of_n(v, 3)
}
