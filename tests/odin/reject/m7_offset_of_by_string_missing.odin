// expect-error: undeclared
// M7: offset_of_by_string reports a missing field at the type argument.
package main

S :: struct { a: u8, b: int }

main :: proc() {
	_ = offset_of_by_string(S, "c")
}
