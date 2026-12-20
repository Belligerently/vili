// expect-error: type-mismatch
// M7: an address taken in place is only known to be aligned to its element (upstream check_atomic_address_alignment).
package main

import "base:intrinsics"

buf: [4]u32

main :: proc() {
	_ = intrinsics.atomic_load((^u64)(&buf[1]))
}
