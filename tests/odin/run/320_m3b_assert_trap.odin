// M3B: a single-value type assertion on the wrong variant traps (the official runtime
// reports it on stderr and traps).
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
	fflush :: proc "c" (f: rawptr) -> i32 ---
}

U :: union { int, f64 }

main :: proc() {
	u: U = 2.5
	printf("%.1f\n", u.(f64))
	fflush(nil)
	printf("%d\n", u.(int))
	fflush(nil)
}
