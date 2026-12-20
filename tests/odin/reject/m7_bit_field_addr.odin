// expect-error: not-assignable
// M7 bit_field: addr (wording follows upstream).
package main

Small :: bit_field u8 {
	lo: u8 | 4,
	hi: u8 | 4,
}

main :: proc() {
	s: Small
	p := &s.lo
	_ = p
}
