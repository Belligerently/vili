// expect-error: invalid-op
// M7: swizzle indices are below the length.
package main

import "base:intrinsics"

main :: proc() {
	a := #simd[4]u32{1, 2, 3, 4}
	v := [3]f32{1, 2, 3}
	i := 1
	_, _, _ = a, v, i
	_ = swizzle(v, 0, 3)
}
