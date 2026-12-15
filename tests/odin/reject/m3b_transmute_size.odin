// expect-error: type-mismatch
package main

main :: proc() {
	x: i32 = 5
	y := transmute(i64)x
	_ = y
}
