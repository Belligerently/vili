// expect-error: invalid-op
// M7: a constant string takes only a constant index (Vili accepted a variable one).
package main

Small :: bit_field u8 {
	lo: u8 | 4,
	hi: u8 | 4,
}

S :: "hello"
main :: proc() {
	i := 2
	b := S[i]
	_ = b
}
