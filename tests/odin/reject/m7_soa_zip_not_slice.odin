// expect-error: type-mismatch
// M7: soa_zip takes slices only (upstream message).
package main

main :: proc() {
	a := []int{1, 2}
	b := [2]f32{1, 2}
	z := soa_zip(a, b)
	_ = z
}
