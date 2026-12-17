// expect-error: invalid-op
// M5.5: a swizzle may not mix `xyzw` and `rgba` letters.
package main

main :: proc() {
	v := [3]int{}
	_ = v.xg
}
