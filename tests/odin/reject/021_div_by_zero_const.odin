// expect-error: div-by-zero-const
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


main :: proc() {
	x: i32 = 10
	y := x / 0
	printf("%d\n", y)
}
