// expect-error: invalid-op
// M5.5: `*p` is parsed (as upstream) and rejected by the checker.
package main
main :: proc() {
	x := 1
	p := &x
	_ = *p
}
