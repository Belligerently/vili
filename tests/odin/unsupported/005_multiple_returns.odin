// expect-unsupported
// Uses a procedure with multiple results.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


divmod :: proc(a, b: i32) -> (i32, i32) {
	return a / b, a % b
}

main :: proc() {
	q, r := divmod(17, 5)
	printf("%d %d\n", q, r)
}
