// expect-error: redeclared
package main

S :: struct { a: int, b: f32, a: u8 }

main :: proc() {
	s: S
	_ = s
}
