// expect-error: type-mismatch
// M7: intrinsics.likely takes a boolean (upstream message).
package main

import "base:intrinsics"

main :: proc() {
	x := 3
	b := intrinsics.likely(x)
	_ = b
}
