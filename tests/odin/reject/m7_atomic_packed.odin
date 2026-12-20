// expect-error: type-mismatch
// M7: a field of a #packed struct may be misaligned.
package main

import "base:intrinsics"

P :: struct #packed { a: u8, b: u32 }
p: P

main :: proc() {
	intrinsics.atomic_store(&p.b, 1)
}
