// expect-error: arg-count
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


mix :: proc(a: i32, b: f64, c: bool) -> f64 { return f64(a) + b if c else b }

main :: proc() {
	printf("%f\n", mix(1, 2.5))
}
