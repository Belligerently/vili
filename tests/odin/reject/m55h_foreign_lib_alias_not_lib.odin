// expect-error: type-mismatch
// M5.5 hardening (R-72): an alias of something other than a foreign library.
package main
foreign libc {
	puts :: proc "c" (s: cstring) -> i32 ---
}
libc :: 3
main :: proc() {}
