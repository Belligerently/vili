// expect-unsupported
// Element-wise arithmetic on `#simd` vectors, valid Odin. Not implemented by Vili yet (M5).
package main

main :: proc() {
	v := (#simd[4]u8)(3)
	w := v + v
	_ = w
}
