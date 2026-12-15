// expect-error: type-mismatch
// A pointer converts to uintptr, not to int.
package main

main :: proc() {
	x := 1
	i := int(&x)
	_ = i
}
