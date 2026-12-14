// expect-error: invalid-op
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


main :: proc() {
	t := true
	f := false
	n := t + f
	printf("%d\n", n)
}
