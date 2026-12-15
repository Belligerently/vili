// M3B: formerly tests/odin/unsupported/011_named_results.odin (refused before M3B); now compiled and
// compared with the official compiler.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


f :: proc(x: i32) -> (r: i32) {
	r = x * 3
	return
}

main :: proc() {
	printf("%d\n", f(7))
}
