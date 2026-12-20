// expect-error: invalid-op
// M7: a constant array takes only a constant index (Vili accepted a variable one).
package main

Small :: bit_field u8 {
	lo: u8 | 4,
	hi: u8 | 4,
}

A :: [3]int{1, 2, 3}
main :: proc() {
	i := 1
	x := A[i]
	_ = x
}
