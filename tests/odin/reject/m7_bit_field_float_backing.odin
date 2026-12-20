// expect-error: type-mismatch
// M7 bit_field: float backing (wording follows upstream).
package main

Small :: bit_field u8 {
	lo: u8 | 4,
	hi: u8 | 4,
}

F :: bit_field f32 {
	a: u8 | 4,
}
main :: proc() {
	f: F
	_ = f
}
