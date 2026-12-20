// Enumerations and bit_sets over endian-specific integers, valid Odin. This was
// unsupported/031 (M5 refused them explicitly); M7 implements them (runtime/177, 178, 182),
// so it moved to run/. The exit status reports the values.
package main

foreign import libc "system:System"

foreign libc {
	exit :: proc "c" (code: i32) ---
}

BigE :: enum u16be { A, B }
BeFlags :: bit_set[0..<8; u32be]
main :: proc() {
	x := BigE.B
	f: BeFlags
	f += {3, 5}
	b := transmute([4]u8)f
	exit(i32(x) * 100 + i32(b[3]))
}
