// expect-error: invalid-op
// M5.5: a swizzle letter beyond the array's length (upstream: at the selector).
package main

main :: proc() {
	v := [3]int{}
	_ = v.xw
}
