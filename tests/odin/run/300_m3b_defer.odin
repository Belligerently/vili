// M3B: formerly tests/odin/unsupported/001_defer.odin (refused before M3B); now compiled and
// compared with the official compiler.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


main :: proc() {
	defer printf("deferred\n")
	printf("body\n")
}
