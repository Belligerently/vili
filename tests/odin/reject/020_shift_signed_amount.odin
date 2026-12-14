// expect-error: shift-signed
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


main :: proc() {
	x: u32 = 1
	n: i32 = 4
	y := x << n
	printf("%u\n", y)
}
