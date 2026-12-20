// expect-error: type-mismatch
// M7 accepted-invalid: a constant cstring has no address to cast to a pointer.
package main

main :: proc() {
	p := rawptr(cstring("hi"))
	_ = p
}
