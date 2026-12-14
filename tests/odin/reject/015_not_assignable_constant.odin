// expect-error: not-assignable
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


LIMIT :: 10

main :: proc() {
	LIMIT = 20
	printf("%lld\n", LIMIT)
}
