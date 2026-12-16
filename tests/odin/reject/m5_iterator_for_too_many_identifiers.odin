// expect-error: arg-count
// M5: an iterator call with results (int, bool) gives at most one identifier (upstream
// check_range_stmt); reported at the identifier too many.
package main

Counter :: struct { n: int }
next :: proc(c: ^Counter) -> (int, bool) {
	if c.n >= 3 { return 0, false }
	c.n += 1
	return c.n, true
}

main :: proc() {
	c: Counter
	for v, i in next(&c) {
		_, _ = v, i
	}
}
