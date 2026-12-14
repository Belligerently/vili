// expect-error: undeclared
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


square :: proc(x: i32) -> i32 { return x * x }

main :: proc() {
	printf("%d\n", cube(3))
}
