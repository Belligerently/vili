// expect-error: invalid-op
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


main :: proc() {
	x: i32 = 5
	y := !x
	printf("%d\n", y)
}
