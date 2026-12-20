// expect-error: invalid-op
// M7: a constant index of a constant string16 is checked against its UTF-16 length.
package main

E :: string16("ab")

main :: proc() {
	x := E[5]
	_ = x
}
