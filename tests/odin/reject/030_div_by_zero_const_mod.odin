// expect-error: div-by-zero-const
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


main :: proc() {
	x: u64 = 10
	y := x % 0
	printf("%llu\n", y)
}
