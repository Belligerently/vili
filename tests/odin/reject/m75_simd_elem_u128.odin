// expect-error: type-mismatch
// M7.5: a 128-bit #simd element type (was accepted).
package main

import "core:fmt"

E :: enum u8 {A, B}

main :: proc() {
	x: #simd[2]u128
	fmt.println(x)
}
