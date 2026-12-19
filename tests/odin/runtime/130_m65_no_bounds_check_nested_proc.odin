// M6.5: `#no_bounds_check` is lexical per procedure: a procedure literal nested in an
// unchecked procedure (or block) starts with checks on, as upstream.
package main

import "core:fmt"

outer :: proc(s: []int, i: int) -> int #no_bounds_check {
	inner :: proc(s: []int, i: int) -> int { return s[i] }
	#no_bounds_check {
		fmt.println("outer", s[i - 1])
		return inner(s, i)
	}
}

main :: proc() {
	a := [4]int{1, 2, 3, 4}
	fmt.println(outer(a[:3], 3))
}
