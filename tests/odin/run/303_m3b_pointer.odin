// M3B: formerly tests/odin/unsupported/004_pointer.odin (refused before M3B); now compiled and
// compared with the official compiler.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


bump :: proc(p: ^i32) {
	p^ += 1
}

main :: proc() {
	x: i32 = 41
	bump(&x)
	printf("%d\n", x)
}
