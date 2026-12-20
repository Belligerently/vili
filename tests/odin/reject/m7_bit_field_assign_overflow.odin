// expect-error: const-overflow
// M7 bit_field: assign overflow (wording follows upstream).
package main

Small :: bit_field u8 {
	lo: u8 | 4,
	hi: u8 | 4,
}

main :: proc() {
	s: Small
	s.hi = 16
}
