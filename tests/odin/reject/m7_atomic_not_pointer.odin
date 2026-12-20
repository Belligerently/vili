// expect-error: type-mismatch
// M7: the first argument must be a pointer (not a multi-pointer).
package main

import "base:intrinsics"

x: [4]i32

main :: proc() {
	p := ([^]i32)(&x[0])
	_ = intrinsics.atomic_load(p)
}
