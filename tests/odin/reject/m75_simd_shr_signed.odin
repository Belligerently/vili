// expect-error: type-mismatch
// M7.5: simd shift amounts as upstream: a typed scalar is refused; lengths must match.
package main

import "base:intrinsics"

main :: proc() {
	v := #simd[4]i32{}
	k: i32 = 2
	_ = intrinsics.simd_shr(v, k)
}
