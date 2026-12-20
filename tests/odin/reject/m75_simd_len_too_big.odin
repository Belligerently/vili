// expect-error: invalid-op
// M7.5: a #simd length above 64 (was accepted).
package main

import "core:fmt"

E :: enum u8 {A, B}

main :: proc() {
	x: #simd[128]u8
	fmt.println(x)
}
