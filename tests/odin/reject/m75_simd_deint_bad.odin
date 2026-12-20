// expect-error: invalid-op
// M7.5: diagnostic of the simd_* intrinsics added in M7.5 (upstream check_builtin_simd_operation).
package main

import "base:intrinsics"

main :: proc() {
	v := #simd[8]i32{}
	a := intrinsics.simd_deinterleave(v, 3)
	_ = a
}
