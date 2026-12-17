// expect-error: missing-return
// M5.5 hardening (R-73): an `or_break` in a declaration can leave the loop, so the
// procedure needs a return (upstream check_has_break).
package main
f :: proc() -> (int, bool) { return 1, true }
a :: proc() -> int {
	for {
		x := f() or_break
		_ = x
	}
}
main :: proc() { _ = a() }
