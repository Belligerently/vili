// expect-error: type-mismatch
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


takes_f64 :: proc(x: f64) -> f64 { return x * 2 }

main :: proc() {
	n: i32 = 3
	printf("%f\n", takes_f64(n))
}
