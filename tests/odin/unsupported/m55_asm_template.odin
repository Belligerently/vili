// M5.5: inline assembly templates are parsed (skipped) and refused explicitly when reached.
package main

import "core:fmt"

main :: proc() {
	add :: asm(a, b: u64) -> (r: u64) {
		add r, a, b
	}
	fmt.println(add(2, 3))
}
