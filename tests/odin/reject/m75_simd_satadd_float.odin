// expect-error: type-mismatch
// M7.5: diagnostic of the simd_* intrinsics added in M7.5 (upstream check_builtin_simd_operation).
package main

import "base:intrinsics"

main :: proc() {
	a := #simd[4]f32{}
	_ = intrinsics.simd_saturating_add(a, a)
}
