// M7: every declaration of a `#+private file` file is private to it, so two such files may
// each declare `helper` (Vili refused the second as a redeclaration).
package main

import "core:fmt"

A, B: int

main :: proc() {
	fmt.println(A, B, from_a())
}
