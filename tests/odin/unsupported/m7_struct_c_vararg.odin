// expect-unsupported
// M7: structs (not raw unions) as #c_vararg elements. Official passes each field in its own
// promoted slot, which is not the C ABI; Vili refuses rather than copy either behaviour.
package main

import "core:c"

W :: struct { a, b: i32 }

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..W) -> c.int ---
}

main :: proc() {
	printf("%d\n", W{1, 2})
}
