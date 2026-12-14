// expect-unsupported
// Uses a procedure declared inside another procedure.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


main :: proc() {
	sq :: proc(x: i32) -> i32 { return x * x }
	printf("%d\n", sq(9))
}
