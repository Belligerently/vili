// expect-error: invalid-op
// M7.5: a #simd length that is not a power of two (was accepted).
package main

import "core:fmt"

E :: enum u8 {A, B}

main :: proc() {
	x: #simd[3]f32
	fmt.println(x)
}
