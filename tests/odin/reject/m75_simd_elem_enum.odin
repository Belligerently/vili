// expect-error: type-mismatch
// M7.5: an enum #simd element type (was accepted).
package main

import "core:fmt"

E :: enum u8 {A, B}

main :: proc() {
	x: #simd[4]E
	fmt.println(x)
}
