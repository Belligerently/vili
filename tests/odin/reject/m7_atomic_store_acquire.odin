// expect-error: invalid-op
// M7: an atomic store may not have acquire semantics.
package main

import "base:intrinsics"

x: i32

main :: proc() {
	intrinsics.atomic_store_explicit(&x, 1, .Acquire)
}
