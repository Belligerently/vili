// expect-error: syntax
// M5.5: Odin has no `0x1p4` literal: the hexadecimal digits end the literal and `p4` is the
// next token (Vili rejected the whole literal at its start).
package main
main :: proc() {
	x := 0x1p4
	_ = x
}
