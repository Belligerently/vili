// expect-error: type-mismatch
// M7.5: diagnostic of the simd_* intrinsics added in M7.5 (upstream check_builtin_simd_operation).
package main

import "base:intrinsics"

main :: proc() {
	a := #simd[4]i32{}
	b := #simd[4]u32{}
	_ = intrinsics.simd_pairwise_add(a, b)
}
