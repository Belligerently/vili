// An empty compound literal of any type is its zero value (T{} in generic code).
package main

import "base:runtime"

zero :: proc($T: typeid) -> T { return T{} }
E :: enum u8 { A = 3, B }

main :: proc() {
	runtime.print_int(zero(int)); runtime.print_string(" ")
	runtime.print_int(int(zero(f64) * 10)); runtime.print_string(" ")
	runtime.print_string(zero(string)); runtime.print_string("|")
	runtime.print_int(int(zero(E))); runtime.print_string(" ")
	p := zero(^int)
	runtime.print_int(p == nil ? 1 : 0); runtime.print_string(" ")
	x := i16{}
	b := bool{}
	runtime.print_int(int(x) + (b ? 5 : 7)); runtime.print_string("\n")
}
