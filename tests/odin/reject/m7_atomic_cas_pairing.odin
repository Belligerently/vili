// expect-error: invalid-op
// M7: the failure ordering of a compare-exchange may not be stronger than its success ordering allows.
package main

import "base:intrinsics"

x: i32

main :: proc() {
	_, _ = intrinsics.atomic_compare_exchange_strong_explicit(&x, 0, 1, .Release, .Acquire)
}
