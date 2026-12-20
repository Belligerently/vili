// expect-error: invalid-op
// M7: the path of `#load` must be a constant string.
package main

main :: proc() {
	p := "m7_load_not_constant.odin"
	x := #load(p)
	_ = x
}
