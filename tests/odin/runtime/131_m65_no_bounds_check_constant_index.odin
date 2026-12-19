// M6.5 final audit: under `#no_bounds_check`, a constant index or slice bound into a
// non-constant operand is not range-checked at compile time (upstream
// `check_index_value`); the procedure tag, the statement directive and the enumerated
// array case. A nested procedure literal starts with checks on again (not exercised here
// at run time: its out-of-range constant would be an error).
package main

import "core:fmt"

f :: proc() #no_bounds_check {
	a := [3]int{1, 2, 3}
	if false {fmt.println(a[3], a[-1])}
	fmt.println(a[2])
}

main :: proc() {
	f()
	a := [5]int{1, 2, 3, 4, 5}
	#no_bounds_check {
		x := a[1:6]
		fmt.println(len(x), x[0])
	}
	#no_bounds_check if false {fmt.println(a[7])}
	E :: enum {
		A,
		B,
	}
	ea: [E]int
	#no_bounds_check if false {fmt.println(ea[E(5)])}
	fmt.println("ok")
}
