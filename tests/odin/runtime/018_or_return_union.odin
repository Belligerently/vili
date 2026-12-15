// or_return with a union error value (nil = success), named and unnamed results.
package main

import "base:runtime"

Err :: union { string, int }

f :: proc(n: int) -> (int, Err) {
	if n < 0 { return 0, "negative" }
	if n > 100 { return 0, n }
	return n * 2, nil
}

g :: proc(n: int) -> (r: int, e: Err) {
	x := f(n) or_return
	y := f(x) or_return
	return x + y, nil
}

main :: proc() {
	for n in ([]int{3, -1, 70, 200}) {
		r, e := g(n)
		runtime.print_int(r)
		runtime.print_string(" ")
		switch v in e {
		case string: runtime.print_string(v)
		case int: runtime.print_int(v)
		case: runtime.print_string("nil")
		}
		runtime.print_string("\n")
	}
}
