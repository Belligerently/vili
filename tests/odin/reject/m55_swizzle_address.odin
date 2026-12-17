// expect-error: not-assignable
// M5.5: a swizzle of two or more elements is an intermediate array value, not addressable.
package main

main :: proc() {
	v := [3]int{}
	_ = &v.xy
}
