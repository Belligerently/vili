// expect-error: type-mismatch
// M7.5: simd shift amounts as upstream: a typed scalar is refused; lengths must match.
package main

import "base:intrinsics"

main :: proc() {
	v := #simd[4]i32{}
	w := #simd[8]u32{}
	_ = intrinsics.simd_shl(v, w)
}
