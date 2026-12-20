// expect-error: type-mismatch
// M7: only scalars can be atomics.
package main

import "base:intrinsics"

S :: struct { a, b: i32 }
s: S

main :: proc() {
	_ = intrinsics.atomic_load(&s)
}
