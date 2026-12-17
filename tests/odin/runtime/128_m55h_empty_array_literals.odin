// M5.5 hardening: an empty enumerated array literal is valid (the count rules apply only
// to literals with elements; the final audit's fix first rejected it, caught by the stdlib survey).
package main

import "core:fmt"

E :: enum {A, B, C}

main :: proc() {
	a := [E]int{}
	b := [4]int{}
	c := #partial [E]int{.B = 2}
	fmt.println(a, b, c)
}
