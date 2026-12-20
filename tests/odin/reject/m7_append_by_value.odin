// expect-error: type-mismatch
// vili-mode: runtime
// M7: a dynamic array passed to append without & is reported at the array, as upstream.
package main

main :: proc() {
	d: [dynamic]int
	append(d, 1)
}
