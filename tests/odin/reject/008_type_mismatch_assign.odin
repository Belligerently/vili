// expect-error: type-mismatch
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


main :: proc() {
	a: i64 = 100
	b: i32 = a
	printf("%d\n", b)
}
