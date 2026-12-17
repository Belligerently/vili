// expect-error: arg-count
// M5.5 hardening (R-72): a call with several results overflowing the fields.
package main
S :: struct { a, b, c: u64 }
two :: proc() -> (u64, u64) { return 1, 2 }
main :: proc() {
	s := S{1, 2, two()}
	_ = s
}
