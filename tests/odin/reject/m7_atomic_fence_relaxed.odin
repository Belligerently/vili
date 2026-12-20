// expect-error: invalid-op
// M7: a relaxed fence orders nothing and is rejected.
package main

import "base:intrinsics"



main :: proc() {
	intrinsics.atomic_thread_fence(.Relaxed)
}
