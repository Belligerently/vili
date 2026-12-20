// expect-error: invalid-op
// M7: struct field alignment directives, checked as upstream.
package main

S :: struct #align(2) #min_field_align(4) { a: u8 }

main :: proc() {
	s: S
	_ = s
}
