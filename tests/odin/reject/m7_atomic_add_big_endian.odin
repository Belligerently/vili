// expect-error: type-mismatch
// M7: read-modify-write arithmetic needs the platform byte order.
package main

import "base:intrinsics"

x: u32be

main :: proc() {
	_ = intrinsics.atomic_add(&x, 1)
}
