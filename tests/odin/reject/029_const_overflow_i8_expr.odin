// expect-error: const-overflow
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


BASE :: 100
main :: proc() {
	v: i8 = BASE + 28
	printf("%d\n", v)
}
