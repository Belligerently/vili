// expect-error: branch
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


main :: proc() {
	x: i32 = 3
	if x > 2 {
		break
	}
	printf("%d\n", x)
}
