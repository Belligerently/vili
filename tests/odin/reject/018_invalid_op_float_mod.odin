// expect-error: invalid-op
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


main :: proc() {
	a: f64 = 7.5
	b: f64 = 2
	c := a % b
	printf("%f\n", c)
}
