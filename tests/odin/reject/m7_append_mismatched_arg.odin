// expect-error: type-mismatch
// vili-mode: runtime
// M7 (difftest m7fuzz --invalid): a container-first group call is reported at the first argument
// the element type does not accept, as upstream.
package main

main :: proc() {
	d: [dynamic; 4]int
	append(&d, 1, "x")
}
