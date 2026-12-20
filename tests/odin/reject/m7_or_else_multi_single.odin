// expect-error: type-mismatch
// M7: a single value where a several-valued default is expected.
package main

next :: proc(n: int) -> (a: int, b: string, ok: bool) {
	return
}

main :: proc() {
	u, v := next(-1) or_else 3
	_, _ = u, v
}
