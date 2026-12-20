// expect-error: type-mismatch
// M7: a slice of pointers is not a valid `#load` type.
package main

main :: proc() {
	x := #load("m7_load_invalid_type.odin", []^int)
	_ = x
}
