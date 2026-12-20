// expect-error: type-mismatch
// M7.5: diagnostic of the simd_* intrinsics added in M7.5 (upstream check_builtin_simd_operation).
package main

import "base:intrinsics"

main :: proc() {
	p := #simd[4]rawptr{}
	v := #simd[4]f32{}
	m := #simd[4]f32{}
	_ = intrinsics.simd_gather(p, v, m)
}
