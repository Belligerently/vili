// expect-error: invalid-op
// M7: struct field alignment directives, checked as upstream.
package main

S :: struct #min_field_align(3) { a: u8 }

main :: proc() {
	s: S
	_ = s
}
