// expect-error: arg-count
// M5.5 hardening (R-72): too few values counting a call's several results (at the closing brace).
package main
S :: struct { a, b, c, d: u64 }
two :: proc() -> (u64, u64) { return 1, 2 }
main :: proc() {
	s := S{two(), 3}
	_ = s
}
