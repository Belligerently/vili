// expect-error: invalid-op
// M6.5: a procedure literal inside a `#no_bounds_check` procedure starts with bounds
// checks on, so its constant out-of-range index is an error (upstream resets the state
// flags per procedure body).
package main

import "core:fmt"

f :: proc() #no_bounds_check {
	g := proc() {
		c := [2]int{}
		fmt.println(c[2])
	}
	g()
}

main :: proc() {
	f()
}
