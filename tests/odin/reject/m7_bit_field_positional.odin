// expect-error: invalid-op
// M7 bit_field: positional (wording follows upstream).
package main

Small :: bit_field u8 {
	lo: u8 | 4,
	hi: u8 | 4,
}

main :: proc() {
	s := Small{1, 2}
	_ = s
}
