// expect-unsupported
// Uses the builtin procedures min, max and abs.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


main :: proc() {
	a: i32 = -7
	b: i32 = 3
	printf("%d %d %d\n", min(a, b), max(a, b), abs(a))
}
