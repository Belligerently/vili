// Element-wise arithmetic on `#simd` vectors, valid Odin. M5 refused it as unsupported
// (unsupported/030); M7 implements it (runtime/170), so it moved to run/.
package main

main :: proc() {
	v := (#simd[4]u8)(3)
	w := v + v
	_ = w
}
