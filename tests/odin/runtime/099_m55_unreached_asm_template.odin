// M5.5: an inline assembly template that the program never reaches does not stop it (upstream
// keeps it out of the minimum dependency set; Vili parses and skips the template).
package main

import "core:fmt"

unused :: asm(a, b: u64) -> (r: u64) [
	#pure,
] {
	add r, a, b
}

main :: proc() {
	fmt.println("ok")
}
