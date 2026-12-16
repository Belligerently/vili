// expect-error: type-mismatch
// M5: a basic constant cast to an array type is a run-time value, not a constant (upstream
// check_cast keeps only #simd casts constant).
package main

main :: proc() {
	A :: ([3]f32)(1.5)
	_ = A
}
