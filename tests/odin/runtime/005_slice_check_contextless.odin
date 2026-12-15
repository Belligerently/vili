package main

import "base:runtime"

cut :: proc "contextless" (s: []u8, lo, hi: int) -> string {
	return string(s[lo:hi])
}

main :: proc() {
	buf := [8]u8{'h', 'e', 'l', 'l', 'o', '!', '?', '.'}
	runtime.print_string(cut(buf[:], 1, 4)); runtime.print_string("\n")
	runtime.print_string(cut(buf[:], 0, 8)); runtime.print_string("\n")
	runtime.print_string(cut(buf[:], 5, 3)); runtime.print_string("\n")
}
