// expect-unsupported
// Uses a struct type and field access.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


Point :: struct {
	x, y: i32,
}

main :: proc() {
	p := Point{3, 4}
	printf("%d\n", p.x * p.y)
}
