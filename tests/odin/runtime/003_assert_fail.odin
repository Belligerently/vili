package main

import "base:runtime"

check :: proc(x: int) {
	assert(x < 3, "x too big")
}

main :: proc() {
	for i in 0..<5 {
		runtime.print_int(i); runtime.print_string("\n")
		check(i)
	}
}
