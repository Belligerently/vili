// expect-error: type-mismatch
package main

// M5: a constant integer is not representable as a boolean (upstream
// `check_representable_as_constant`), even through a typed constant.

main :: proc() {
	x := b32(i64(1))
	_ = x
}
