// expect-unsupported
// Imports core:fmt instead of using libc printf.
package main

import "core:fmt"

main :: proc() {
	x := 6 * 7
	fmt.println("answer:", x)
}
