// expect-unsupported
// Uses named results with a bare return.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


f :: proc(x: i32) -> (r: i32) {
	r = x * 3
	return
}

main :: proc() {
	printf("%d\n", f(7))
}
