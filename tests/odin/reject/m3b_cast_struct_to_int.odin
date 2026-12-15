// expect-error: type-mismatch
// An invalid conversion from an aggregate.
package main

S :: struct { a: int }

main :: proc() {
	s: S
	i := int(s)
	_ = i
}
