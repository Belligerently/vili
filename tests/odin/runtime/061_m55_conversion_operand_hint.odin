package main

// M5.5: a conversion's implicit-selector or untyped compound operand takes the target type
// (`Major(.Bytes)`), and `min`/`max` of endian-specific integers (stdlib survey).
import "core:fmt"
Major :: enum u8 { Unsigned, Negative, Bytes, Text, Array, Map }
P :: struct { x, y: int }
main :: proc() {
	m := Major.Text
	fmt.println(m >= Major(.Bytes) && m <= Major(.Map), u8(Major(.Array)))
	fmt.println(max(u128be), min(i16le), max(u32be) == 0xffff_ffff)
	q := (P)({1, 2})
	fmt.println(q, P({3, 4}))
}
