// M7: simd_extract/simd_replace with non-constant (in-range) indices (core:hash/xxhash).
package main

import "core:fmt"
import "base:intrinsics"

main :: proc() {
	a := #simd[8]u16{1, 2, 3, 4, 5, 6, 7, 8}
	f := #simd[4]f64{0.5, 1.5, 2.5, 3.5}
	for i in 0..<8 {
		a = intrinsics.simd_replace(a, uint(i), intrinsics.simd_extract(a, uint(7 - i)) * 10)
	}
	s := 0.0
	for i in uint(0)..<4 { s += intrinsics.simd_extract(f, i) }
	j := 2
	f = intrinsics.simd_replace(f, uint(j), -1)
	fmt.println(a, s, f, intrinsics.simd_extract(f, uint(j + 1)))
}
