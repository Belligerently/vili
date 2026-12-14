// expect-error: type-mismatch
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


main :: proc() {
	a: i32 = 5
	b: u32 = 7
	c := a + b
	printf("%d\n", c)
}
