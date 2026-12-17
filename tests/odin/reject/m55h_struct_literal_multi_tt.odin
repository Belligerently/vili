// expect-error: type-mismatch
// M5.5 hardening (R-72): a call's result of the wrong type for its field.
package main
S :: struct { a: u64, b: string }
two :: proc() -> (u64, u64) { return 1, 2 }
main :: proc() {
	s := S{two()}
	_ = s
}
