// expect-error: arg-count
// M7: swizzle needs at least two indices.
package main

import "base:intrinsics"

main :: proc() {
	a := #simd[4]u32{1, 2, 3, 4}
	v := [3]f32{1, 2, 3}
	i := 1
	_, _, _ = a, v, i
	_ = swizzle(v, 1)
}
