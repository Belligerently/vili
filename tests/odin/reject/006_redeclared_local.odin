// expect-error: redeclared
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


main :: proc() {
	x: i32 = 1
	y: i32 = 2
	x := y + 1
	printf("%d\n", x)
}
