// expect-error: type-mismatch
// M7.5: a #simd element type of non-native byte order (was accepted).
package main

import "core:fmt"

E :: enum u8 {A, B}

main :: proc() {
	x: #simd[4]u32be
	fmt.println(x)
}
