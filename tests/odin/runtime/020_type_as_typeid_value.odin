// A type used as a typeid value: argument, variable, comparison, compound-literal element.
package main

import "base:runtime"

f :: proc(t: typeid) -> bool { return t == int }

main :: proc() {
	a: typeid = int
	b := typeid_of(f32)
	runtime.print_int(int(a == int)); runtime.print_string("\n")
	runtime.print_int(int(b == f32)); runtime.print_string("\n")
	runtime.print_int(int(f(int))); runtime.print_string("\n")
	runtime.print_int(int(f(i8))); runtime.print_string("\n")
	ts := [2]typeid{int, string}
	runtime.print_int(int(ts[1] == string)); runtime.print_string("\n")
}
