// expect-error: invalid-op
// #packed and #align together (checked before the alignment value).
package main

S :: struct #packed #align(8) { a: u8 }

main :: proc() {
	s: S
	_ = s
}
