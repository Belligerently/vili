// expect-unsupported
// Uses a distinct type.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


Meters :: distinct f64

main :: proc() {
	m: Meters = 2.5
	m *= 2
	printf("%f\n", f64(m))
}
