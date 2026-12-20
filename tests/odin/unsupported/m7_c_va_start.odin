// expect-unsupported
// M7: c_va_start needs a #c_vararg parameter, which Vili does not implement.
package main

import "base:intrinsics"

f :: proc "c" (n: i32, #c_vararg args: ..any) {
	list: intrinsics.c_va_list
	intrinsics.c_va_start(&list, args)
	intrinsics.c_va_end(&list)
}

main :: proc() {
	f(1, 2)
}
