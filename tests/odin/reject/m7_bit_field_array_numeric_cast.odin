// expect-error: type-mismatch
// M7 bit_field: array numeric cast (wording follows upstream).
package main
Wide :: bit_field [2]u8 {
	a: u8 | 8,
}
main :: proc() {
	w: Wide
	x := int(w)
	_ = x
}
