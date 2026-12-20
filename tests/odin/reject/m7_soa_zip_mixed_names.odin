// expect-error: syntax
// M7: soa_zip arguments are all named or all positional.
package main

main :: proc() {
	a := []int{1, 2}
	b := []f32{1, 2}
	z := soa_zip(x = a, b)
	_ = z
}
