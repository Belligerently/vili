// expect-error: invalid-op
// The error is reported at the parenthesis, as upstream.
package main

S :: struct #align(3) { a: int }

main :: proc() {
	s: S
	_ = s
}
