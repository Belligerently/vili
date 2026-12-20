// expect-error: type-mismatch
// M7: the default of a several-valued `or_else` must have exactly the same values.
package main

next :: proc(n: int) -> (a: int, b: string, ok: bool) {
	return
}

main :: proc() {
	u, v := next(-1) or_else next(4)
	_, _ = u, v
}
