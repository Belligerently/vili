// expect-error: invalid-op
package main

named :: proc() -> (r: int) {
	defer r = 99
	r = 5
	return
}

main :: proc() {
	_ = named()
}
