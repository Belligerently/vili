// expect-error: syntax
// M6.5: an expression statement is not one of the statements `#bounds_check` applies to.
package main

foreign import libc "system:System"
foreign libc {
	puts :: proc "c" (s: cstring) -> i32 ---
}

main :: proc() {
	#bounds_check puts("x")
}
