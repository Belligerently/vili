package main

import "base:runtime"

main :: proc() {
	s := []int{1, 2, 3}
	t := s[1:]
	runtime.print_int(len(t)); runtime.print_string("\n")
	n := 5
	u := s[:n]
	runtime.print_int(len(u)); runtime.print_string("\n")
}
