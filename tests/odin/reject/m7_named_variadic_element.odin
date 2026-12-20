// expect-error: type-mismatch
// M7: a named variadic argument is a slice, not one element (Vili accepted this before M7).
package main

f :: proc(xs: ..int) {}

main :: proc() {
	f(xs = 7)
}
