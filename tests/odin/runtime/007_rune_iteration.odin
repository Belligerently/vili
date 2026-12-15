package main

import "base:runtime"

count_runes :: proc(s: string) -> (n: int, last: int) {
	for _, i in s {
		n += 1
		last = i
	}
	return
}

main :: proc() {
	s := "héllo, 世界! ✓"
	for r, i in s {
		runtime.print_int(i); runtime.print_string(":")
		runtime.print_int(int(r)); runtime.print_string(" ")
		if r == ',' { continue }
		if r == '!' { break }
	}
	runtime.print_string("\n")
	n, last := count_runes(s)
	runtime.print_int(n); runtime.print_string(" "); runtime.print_int(last); runtime.print_string("\n")
	for r in "a\xffb" {
		runtime.print_int(int(r)); runtime.print_string(" ")
	}
	runtime.print_string("\n")
	raw := []u8{0xe4, 0xb8}
	bad := string(raw)
	for r, i in bad {
		runtime.print_int(i); runtime.print_string("="); runtime.print_int(int(r)); runtime.print_string(" ")
	}
	runtime.print_string("\n")
}
