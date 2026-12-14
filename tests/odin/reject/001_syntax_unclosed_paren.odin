// expect-error: syntax
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


main :: proc() {
	x := (1 + 2 * 3
	printf("%lld\n", x)
}
