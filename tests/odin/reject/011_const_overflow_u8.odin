// expect-error: const-overflow
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


main :: proc() {
	x: u8 = 256
	printf("%u\n", x)
}
