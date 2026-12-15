// expect-error: type-mismatch
// `$name` on an ordinary variable outside a parameter list (found by difftest fuzz).
package main

main :: proc() {
	b := 3
	c := $b * 4
	_ = c
}
