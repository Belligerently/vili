package main

import "base:runtime"

main :: proc() {
	s := make([]int, 3)
	i := 2
	for j in 0..<4 {
		i = j
		runtime.print_int(s[i]); runtime.print_string("\n")
	}
}
