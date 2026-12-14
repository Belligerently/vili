// expect-error: syntax
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


main :: proc() {
	a: i32 = 4
	b := a 2
	printf("%d\n", b)
}
