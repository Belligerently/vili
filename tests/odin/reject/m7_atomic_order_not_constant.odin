// expect-error: type-mismatch
// M7: orderings must be constant Atomic_Memory_Order values.
package main

import "base:intrinsics"

x: i32

main :: proc() {
	o := intrinsics.Atomic_Memory_Order.Acquire
	_ = intrinsics.atomic_load_explicit(&x, o)
}
