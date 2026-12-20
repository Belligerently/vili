// expect-error: type-mismatch
// M7: read-modify-write arithmetic needs an integer-like type (exchange takes floats).
package main

import "base:intrinsics"

f: f32

main :: proc() {
	_ = intrinsics.atomic_add(&f, 1)
}
