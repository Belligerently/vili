// expect-error: missing-return
// M5.5 hardening (R-73): upstream counts an `or_break` anywhere inside a labelled loop,
// even in a nested loop, as a way out of it.
package main
f :: proc() -> (int, bool) { return 1, true }
a :: proc() -> int {
	outer: for {
		for {
			_ = f() or_break
		}
	}
}
main :: proc() { _ = a() }
