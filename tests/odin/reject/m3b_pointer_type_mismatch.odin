// expect-error: type-mismatch
// ^int does not convert implicitly to ^f64.
package main

main :: proc() {
	p: ^int = nil
	q: ^f64 = p
	_ = q
}
