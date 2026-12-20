// expect-error: type-mismatch
// M7.5: diagnostic of the simd_* intrinsics added in M7.5 (upstream check_builtin_simd_operation).
package main

import "base:intrinsics"

main :: proc() {
	v := #simd[16]f32{}
	_ = intrinsics.simd_runtime_swizzle(v, v)
}
