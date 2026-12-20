// expect-error: type-mismatch
// M7.5 final audit: upstream refuses fused_mul_add on floats of the other byte order.
package main

import "base:intrinsics"

main :: proc() {
	b: f32be = 2
	_ = intrinsics.fused_mul_add(b, b, b)
}
