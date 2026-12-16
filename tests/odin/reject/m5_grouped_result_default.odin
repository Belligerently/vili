// expect-error: syntax
// M5: a default value applies to a single parameter or result only (upstream parser),
// reported at the token after the value.
package main

grouped :: proc() -> (x, y: i32 = 3) {
	return
}

main :: proc() {
	_, _ = grouped()
}
