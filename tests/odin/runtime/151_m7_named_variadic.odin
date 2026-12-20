// M7 (ols printer cons(elems = {lhs, rhs})): a named argument for a variadic parameter is the slice itself (upstream), a literal of it, a slice or a slice expression.
package main

import "core:fmt"

f :: proc(xs: ..int, tag := "t") {
	fmt.println(len(xs), xs, tag)
}

main :: proc() {
	f(xs = {1, 2, 3})
	s := []int{4, 5}
	f(xs = s, tag = "s")
	f(tag = "none")
	arr := [2]int{8, 9}
	f(xs = arr[:])
}
