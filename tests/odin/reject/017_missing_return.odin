// expect-error: missing-return
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


sign :: proc(x: i32) -> i32 {
	if x > 0 {
		return 1
	} else if x < 0 {
		return -1
	}
}

main :: proc() {
	printf("%d\n", sign(5))
}
