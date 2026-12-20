// expect-error: invalid-op
// M7: an atomic load may not have release semantics (upstream check_builtin_procedure).
package main

import "base:intrinsics"

x: i32

main :: proc() {
	_ = intrinsics.atomic_load_explicit(&x, .Release)
}
