// expect-error: const-overflow
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


LIMIT :: 10
main :: proc() {
	y: u32 = LIMIT - 11
	printf("%u\n", y)
}
