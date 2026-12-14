// expect-error: branch
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


main :: proc() {
	x: i32 = 0
	switch x {
	case 0:
		if x == 0 {
			fallthrough
		}
	case 1:
		printf("one\n")
	}
}
