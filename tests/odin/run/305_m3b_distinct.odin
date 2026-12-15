// M3B: formerly tests/odin/unsupported/006_distinct.odin (refused before M3B); now compiled and
// compared with the official compiler.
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
