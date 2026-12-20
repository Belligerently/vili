// expect-error: arg-count
// M7: builtin arity errors are reported at the closing parenthesis.
package main

import "base:intrinsics"



main :: proc() {
	intrinsics.atomic_thread_fence()
}
