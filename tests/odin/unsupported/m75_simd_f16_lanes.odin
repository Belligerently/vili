// expect-unsupported
// M7.5: simd_* arithmetic on f16 lanes. Upstream accepts it (the lanes are floats); Vili's
// lane lowering has no f16 arithmetic, so it is refused as unsupported (before M7.5 it was
// wrongly refused as a type mismatch). Operators on #simd f16 values (c + c) are supported.
package main

import "base:intrinsics"
import "core:fmt"

main :: proc() {
	c := #simd[8]f16{1, 2, 3, 4, 5, 6, 7, 8.5}
	fmt.println(c + c, intrinsics.simd_add(c, c))
}
