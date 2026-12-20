// M7: `or_else` on an expression with several values before its last (markdown-preview's
// `p, slot = next_box(..) or_else (next_box(..) or_return)`): the values, or those of the
// default, an expression of the same types. Not covered here: a plain call as the default
// when the left side fails; the official compiler (dev-2026-12) returns the left side's
// values for it at -o:none and garbage at -o:speed, so it cannot be the oracle (see
// m7/report/WORKLOG.md).
package main

import "core:fmt"

next :: proc(n: int) -> (a: int, b: string, ok: bool) {
	if n > 0 {
		return n, "pos", true
	}
	return
}

pair :: proc() -> (int, string) {
	return -1, "fallback"
}

pick :: proc(n: int) -> (a: int, b: string, ok: bool) {
	a, b = next(n) or_else (next(n + 5) or_return)
	return a, b, true
}

main :: proc() {
	x, y := next(3) or_else pair()
	fmt.println(x, y)
	fmt.println(pick(2))
	fmt.println(pick(-2))
	fmt.println(pick(-9))
	p, q := next(7) or_else (next(1) or_else pair())
	fmt.println(p, q)
}
