// expect-error: invalid-op
// M7: simd_shuffle indices are below twice the length.
package main

import "base:intrinsics"

main :: proc() {
	a := #simd[4]u32{1, 2, 3, 4}
	v := [3]f32{1, 2, 3}
	i := 1
	_, _, _ = a, v, i
	_ = intrinsics.simd_shuffle(a, a, 0, 8)
}
