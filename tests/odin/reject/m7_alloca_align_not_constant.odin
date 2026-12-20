// expect-error: invalid-op
// M7: intrinsics.alloca's alignment must be a constant (upstream message).
package main

import "base:intrinsics"

main :: proc() {
	a := 16
	p := intrinsics.alloca(32, a)
	_ = p
}
