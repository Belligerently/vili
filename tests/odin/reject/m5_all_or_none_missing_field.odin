// expect-error: invalid-op
// M5: a literal of an `#all_or_none` struct that sets some fields must set all of them.
package main
S :: struct #all_or_none { a, b: int }
main :: proc() {
	s := S{a = 1}
	_ = s
}
