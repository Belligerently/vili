// expect-error: redeclared
// M7 bit_field: duplicate (wording follows upstream).
package main

Small :: bit_field u8 {
	lo: u8 | 4,
	hi: u8 | 4,
}

F :: bit_field u8 {
	a: u8 | 2,
	a: u8 | 2,
}
main :: proc() {
	f: F
	_ = f
}
