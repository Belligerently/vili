// expect-error: type-mismatch
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


half :: proc(x: f64) -> i32 {
	return x / 2
}

main :: proc() {
	printf("%d\n", half(3))
}
