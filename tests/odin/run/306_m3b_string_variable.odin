// M3B: formerly tests/odin/unsupported/008_string_variable.odin (refused before M3B); now compiled and
// compared with the official compiler.
package main

foreign import libc "system:System"
foreign libc {
	printf :: proc "c" (fmt: cstring, #c_vararg args: ..any) -> i32 ---
}


main :: proc() {
	s := "hello"
	printf("%lld\n", len(s))
}
