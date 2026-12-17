// expect-error: missing-return
// M5.5 hardening (R-73): an `or_break` nested in the fallback of `or_else` still leaves
// the loop (upstream tests/issues 7938).
package main
f :: proc() -> (int, bool) { return 42, false }
a :: proc() -> int {
	for {
		_ = f() or_else (f() or_break)
	}
}
main :: proc() { _ = a() }
