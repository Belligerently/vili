// expect-error: type-mismatch
// M7 bit_field: intrinsic field (wording follows upstream).
package main

Small :: bit_field u8 {
	lo: u8 | 4,
	hi: u8 | 4,
}

import "base:intrinsics"
main :: proc() {
	x := intrinsics.type_field_bit_offset(Small, "zz")
	_ = x
}
