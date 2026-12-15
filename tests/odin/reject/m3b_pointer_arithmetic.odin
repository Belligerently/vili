// expect-error: type-mismatch
// Odin has no C-style pointer arithmetic on ^T.
package main

main :: proc() {
	x := 1
	p := &x
	q := p + 1
	_ = q
}
