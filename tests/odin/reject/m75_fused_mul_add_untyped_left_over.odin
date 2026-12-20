// expect-error: type-mismatch
// M7.5: upstream converts fused_mul_add's untyped operands pairwise (b to a, a to b, c to
// a, a to c), so here the `2` stays untyped and the types do not match.
package main

import "base:intrinsics"

main :: proc() {
	x := f64(0.25)
	_ = intrinsics.fused_mul_add(1.5, 2, x)
}
