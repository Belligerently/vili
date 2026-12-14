// expect-error: arg-count
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


add :: proc(a, b: i32) -> i32 { return a + b }

main :: proc() {
	printf("%d\n", add(1, 2, 3))
}
