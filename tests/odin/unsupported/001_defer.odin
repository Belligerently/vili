// expect-unsupported
// Uses defer (outside the M1 subset).
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


main :: proc() {
	defer printf("deferred\n")
	printf("body\n")
}
