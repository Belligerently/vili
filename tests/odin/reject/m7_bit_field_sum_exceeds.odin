// expect-error: type-mismatch
// M7 bit_field: sum exceeds (wording follows upstream).
package main

Small :: bit_field u8 {
	lo: u8 | 4,
	hi: u8 | 4,
}

F :: bit_field u8 {
	a: u8 | 5,
	b: u8 | 4,
}
main :: proc() {
	f: F
	_ = f
}
