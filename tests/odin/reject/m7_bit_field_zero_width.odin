// expect-error: invalid-op
// M7 bit_field: zero width (wording follows upstream).
package main

Small :: bit_field u8 {
	lo: u8 | 4,
	hi: u8 | 4,
}

F :: bit_field u32 {
	a: u8 | 0,
}
main :: proc() {
	f: F
	_ = f
}
