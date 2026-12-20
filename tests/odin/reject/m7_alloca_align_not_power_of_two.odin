// expect-error: invalid-op
// M7: intrinsics.alloca's alignment must be a power of 2 or 0.
package main

import "base:intrinsics"

main :: proc() {
	p := intrinsics.alloca(32, 24)
	_ = p
}
