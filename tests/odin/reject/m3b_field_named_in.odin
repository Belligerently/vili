// expect-error: syntax
package main

S :: struct { in: int }

main :: proc() {
	s: S
	_ = s
}
