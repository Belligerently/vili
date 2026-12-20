// expect-error: type-mismatch
// M7 bit_field: float field (wording follows upstream).
package main

Small :: bit_field u8 {
	lo: u8 | 4,
	hi: u8 | 4,
}

F :: bit_field u32 {
	a: f32 | 8,
}
main :: proc() {
	f: F
	_ = f
}
