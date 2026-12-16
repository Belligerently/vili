// expect-unsupported
// M5: enumerations and bit_sets over endian-specific integers (valid Odin) are refused
// explicitly.
package main
BigE :: enum u16be { A, B }
BeFlags :: bit_set[0..<8; u32be]
main :: proc() {
	x := BigE.B
	f: BeFlags
	_ = f
	_ = x
}
