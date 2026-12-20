// expect-error: invalid-op
// M7: the locality of intrinsics.prefetch_* must be a constant integer in 0..=3.
package main

import "base:intrinsics"

main :: proc() {
	x := 1
	intrinsics.prefetch_read_data(&x, 4)
}
