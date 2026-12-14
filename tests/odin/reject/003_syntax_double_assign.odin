// expect-error: syntax
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


main :: proc() {
	x: i32 = 1
	x = = 2
	printf("%d\n", x)
}
